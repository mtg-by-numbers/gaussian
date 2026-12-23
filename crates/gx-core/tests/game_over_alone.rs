//! A departure that ends the game is its `SeatLeaves` and then `GameOver`
//! alone (CR 104.2a, 104.4a, 800.4a; 13 "Lifetimes of a departure", #468):
//! the 800.4a steps would make a state nothing reads again, so no object
//! ceases, no control effect ends, nothing is exiled, and the final store
//! keeps the leavers' objects. The `GameOver` batch also clears the
//! tail-owed bit the `SeatLeaves` batch set (#584). A departure that does
//! not end the game is unchanged (its rows are pinned in
//! `departure_walks.rs`). Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::verify::{GAME_OVER, TAIL_OWED};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const ROUTINE: u16 = 7;
/// An invented 2/2 creature.
const BEAR: u16 = 101;
const PLAYER: [Target; 1] = [Target::plain(0, 0, true)];
/// The seat header's `flags` byte (13-seat-header.toml).
const FLAGS: usize = 7;

/// Every library card: "target player loses the game", costing nothing; the
/// two replacement stubs are artifacts.
struct Book {
    ops: [Op; 4],
    n: usize,
}

impl Book {
    fn spell(&self) -> Spell<'_> {
        Spell {
            targets: &PLAYER,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            BEAR => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            stub::NOBODY_LOSES | stub::DROPS_ALL_LEAVES => Face {
                types: types::ARTIFACT,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

/// A `Full` log of fixed size.
struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    book: Book,
    next: u16,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game (`seats` 2 for a duel) at its first decision.
    fn new(seed: u64, seats: usize) -> W {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("LOSE_GAME r0\nRET", &mut ops).unwrap() + 1;
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            book: Book { ops, n },
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(seed));
        let deck = [1u16; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks[..seats],
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
                .unwrap(),
        )
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Puts `card` onto the battlefield under `owner`.
    fn create(&mut self, card: u16, owner: u8) {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
    }

    /// Seat `s` concedes; returns whether a batch was proposed and the log
    /// row before it.
    fn concede(&mut self, s: u8) -> (bool, usize) {
        let from = self.log.n;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let armed = gx_alloc::check::arm();
        let r = game::leave(&mut cx, 1 << s).unwrap();
        assert_eq!(armed.disarm(), 0, "no allocation");
        (r, from)
    }

    fn owned_by(&self, s: u8) -> usize {
        self.g
            .slots
            .iter()
            .filter(|x| x.zone != zone::NONE && x.owner() == s)
            .count()
    }

    fn flags(&mut self) -> u8 {
        self.g.regions().header.seat_fields[FLAGS]
    }

    fn rows(&self, from: usize, kind: K) -> Vec<Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .copied()
            .filter(|e| e.event_kind() == Some(kind))
            .collect()
    }

    fn ceased(&self, from: usize) -> usize {
        self.rows(from, K::ZoneMove)
            .iter()
            .filter(|e| e.cause == Cause::Cease as u8)
            .count()
    }
}

impl W {
    fn em(&mut self, ev: Event) {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
    }

    /// Answers entry 0 from the first decision until a `Priority` one.
    fn priority(&mut self) -> Decision {
        let mut d = self.step();
        for _ in 0..200 {
            if d.kind == DecisionKind::Priority {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("no priority");
    }

    /// The seat with priority passes once (the `Sba` pass runs before the
    /// next priority); returns the outcome and the log row before it.
    fn pass(&mut self) -> (Outcome, usize) {
        let d = self.step();
        let from = self.log.n;
        let armed = gx_alloc::check::arm();
        let o = self.apply(&d, 0);
        assert_eq!(armed.disarm(), 0, "no allocation");
        (o, from)
    }

    fn battlefield(&self, s: u8) -> usize {
        let bf = zone::battlefield(n4::N);
        self.g
            .slots
            .iter()
            .filter(|x| x.zone == bf && x.owner() == s)
            .count()
    }

    /// Asserts the rows since `from`: after the last `SeatLeaves` no 800.4a
    /// step, and one `GameOver` naming `winners`, alone in its batch beside
    /// `TailOwed` 0; the tail-owed bit is clear.
    fn over_alone(&mut self, from: usize, winners: u32) {
        let rows = &self.log.ev[from..self.log.n.min(8192)];
        let last = rows
            .iter()
            .rposition(|e| e.event_kind() == Some(K::SeatLeaves))
            .expect("SeatLeaves");
        // The departure's rows: a move by `Cease` or `Leave`, a control
        // effect's end, a dropped trigger, a delayed record's or a shield's
        // end (the resolving spell's own move to the graveyard is not one).
        let steps = [K::CeEnd, K::DelayedEnd, K::ShieldEnd];
        let leave = [Cause::Cease as u8, Cause::Leave as u8];
        let after = rows[last..]
            .iter()
            .filter(|e| {
                e.event_kind().is_some_and(|k| steps.contains(&k))
                    || (e.event_kind() == Some(K::ZoneMove) && leave.contains(&e.cause))
                    || (e.event_kind() == Some(K::PopStack) && e.cause == Cause::Cease as u8)
            })
            .count();
        assert_eq!(after, 0, "#468: no 800.4a step after the last SeatLeaves");
        let over: Vec<Event> = self.rows(from, K::GameOver);
        assert_eq!(over.len(), 1);
        assert_eq!(over[0].b, winners, "104.2a, 104.4a");
        let alone = rows.iter().filter(|e| e.batch == over[0].batch).all(|e| {
            e.event_kind() == Some(K::GameOver) || (e.event_kind() == Some(K::TailOwed) && e.b == 0)
        });
        assert!(alone, "#468: GameOver alone in its batch");
        assert!(over[0].batch > rows[last].batch, "after SeatLeaves");
        assert_eq!(self.flags() & TAIL_OWED, 0, "the tail-owed bit is clear");
        assert_ne!(self.flags() & GAME_OVER, 0);
    }
}

/// CR 104.2a, 704.5a, 800.4a (#468): seats 1, 2 and 3 reach 0 life at
/// once; the `Sba` pass's `SeatLeaves` batch ends the game, so the next
/// batch is `GameOver` alone, naming seat 0, and the leavers' battlefield
/// and library cards are still in the store.
#[test]
fn three_losers_at_once_end_the_game_with_game_over_alone() {
    let mut w = W::new(31, 4);
    w.create(BEAR, 3);
    w.priority();
    let owned = [w.owned_by(1), w.owned_by(2), w.owned_by(3)];
    for s in 1..4 {
        w.em(Event::lose_life(0, s, 20, 0));
    }
    let (o, from) = w.pass();
    assert_eq!(o, Outcome::Over);
    w.over_alone(from, 1);
    assert_eq!(w.ceased(from), 0, "800.4a's steps are not staged");
    assert_eq!([w.owned_by(1), w.owned_by(2), w.owned_by(3)], owned);
    assert_eq!(w.battlefield(3), 1, "the leaver's creature is kept");
}

/// CR 104.4a, 704.5a (#468): every seat reaches 0 life at once: a draw,
/// `GameOver` with no winner, alone, every object kept.
#[test]
fn every_seat_losing_at_once_is_a_draw_with_game_over_alone() {
    let mut w = W::new(32, 4);
    w.priority();
    let owned = w.owned_by(0);
    for s in 0..4 {
        w.em(Event::lose_life(0, s, 20, 0));
    }
    let (o, from) = w.pass();
    assert_eq!(o, Outcome::Over);
    w.over_alone(from, 0);
    assert_eq!(w.ceased(from), 0);
    assert_eq!(w.owned_by(0), owned);
}

/// CR 104.2a, 104.3a (#468): a concession in a duel: `SeatLeaves` (with
/// `TailOwed` 1), then `GameOver` (with `TailOwed` 0), nothing else.
#[test]
fn a_concession_ending_a_duel_is_seat_leaves_then_game_over() {
    let mut w = W::new(33, 2);
    w.priority();
    let owned = w.owned_by(1);
    let (r, from) = w.concede(1);
    assert!(r);
    w.over_alone(from, 1);
    let rows = &w.log.ev[from..w.log.n];
    let kinds: Vec<(K, u32)> = rows
        .iter()
        .filter_map(|e| e.event_kind().map(|k| (k, e.b)))
        .filter(|(k, _)| *k != K::ChoiceMade)
        .collect();
    assert_eq!(
        kinds,
        [
            (K::SeatLeaves, 1 << 1),
            (K::TailOwed, 1),
            (K::TailOwed, 0),
            (K::GameOver, 1),
        ]
    );
    assert_eq!(w.owned_by(1), owned, "#468: kept");
}

/// CR 104.2a, 104.3 (#468): the lose-the-game op ends a duel: its batch
/// holds `SeatLeaves`, the next `GameOver` alone.
#[test]
fn the_lose_game_op_ending_a_duel_is_seat_leaves_then_game_over() {
    let mut w = W::new(34, 2);
    let mut d = w.step();
    for _ in 0..200 {
        if d.kind == DecisionKind::Priority && d.seat == 0 && d.count > 1 {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    let target = decision(w.apply(&d, 1));
    let owned = w.owned_by(1);
    let mut o = w.apply(&target, 1);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    for _ in 0..8 {
        let Outcome::Decision(d) = o else { break };
        o = w.apply(&d, 0);
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(o, Outcome::Over);
    w.over_alone(from, 1);
    assert_eq!(w.ceased(from), 0);
    assert_eq!(w.owned_by(1), owned, "#468: kept");
}

/// CR 800.4a (#468, the comparison): a departure that does not end the
/// game still stages every 800.4a step (its rows are pinned bit for bit in
/// `departure_walks.rs`): seat 3 concedes at four seats, its cards cease,
/// no `GameOver`.
#[test]
fn a_departure_that_does_not_end_the_game_runs_every_step() {
    let mut w = W::new(35, 4);
    w.create(BEAR, 3);
    w.priority();
    let (r, from) = w.concede(3);
    assert!(r);
    assert_eq!(w.owned_by(3), 0, "800.4a: nothing of seat 3's is left");
    assert!(w.ceased(from) > 0);
    assert!(w.rows(from, K::GameOver).is_empty());
    assert_eq!(w.flags() & TAIL_OWED, 0);
}

/// CR 104.2a, 800.4a (#468): an earlier departure's rest is owed (seats 2
/// and 3 left, the tail-owed bit set, their objects not yet ceased) when
/// seat 1's concession ends the game: the game ends with that rest
/// dropped, no `Cease` row, the bit clear.
#[test]
fn an_owed_rest_is_dropped_when_the_game_ends() {
    let mut w = W::new(36, 4);
    w.priority();
    let owned = [w.owned_by(2), w.owned_by(3)];
    for s in 2..4 {
        w.em(Event::new(K::SeatLeaves, 0).with_b(1 << s));
    }
    w.em(Event::new(K::TailOwed, 0).with_b(1));
    let (r, from) = w.concede(1);
    assert!(r);
    w.over_alone(from, 1);
    assert_eq!(w.ceased(from), 0);
    assert_eq!([w.owned_by(2), w.owned_by(3)], owned, "the rest is dropped");
}
