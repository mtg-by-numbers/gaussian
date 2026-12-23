//! Every departure is `SeatLeaves` first, then the 800.4a steps (CR 104.3a,
//! 800.4a; 13 "Split departure", #423): a concession and the lose-the-game
//! op stage the seat's `SeatLeaves` (and the tail-owed bit) alone in a first
//! batch, and the departure follows in the next batches for the seats whose
//! left flag is then set, as the `Sba` pass does. So a replacement that
//! drops `SeatLeaves` drops the whole departure: nothing ceases, the seat
//! plays on and the tail-owed bit ends clear. Every engine call runs armed
//! with zero allocations.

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
const PLAYER: [Target; 1] = [Target::plain(0, 0, true)];
/// The seat header's `left` and `flags` bytes (13-seat-header.toml).
const LEFT: usize = 4;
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

    /// Seat 0 casts "target player loses the game" at seat `t` and every
    /// seat passes until it resolved; returns the log row before the passes.
    fn lose(&mut self, t: u16) -> usize {
        let mut d = self.step();
        for _ in 0..200 {
            if d.kind == DecisionKind::Priority && d.seat == 0 && d.count > 1 {
                break;
            }
            d = decision(self.apply(&d, 0));
        }
        assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 0));
        let target = decision(self.apply(&d, 1));
        assert_eq!(target.kind, DecisionKind::Choose);
        let mut o = self.apply(&target, t);
        let from = self.log.n;
        let armed = gx_alloc::check::arm();
        for _ in 0..16 {
            if self.on_stack() == 0 {
                break;
            }
            o = self.apply(&decision(o), 0);
        }
        assert_eq!(armed.disarm(), 0, "no allocation");
        assert_eq!(self.on_stack(), 0, "the spell resolved");
        from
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

    fn on_stack(&self) -> usize {
        let st = zone::stack(n4::N);
        self.g.slots.iter().filter(|s| s.zone == st).count()
    }

    fn owned_by(&self, s: u8) -> usize {
        self.g
            .slots
            .iter()
            .filter(|x| x.zone != zone::NONE && x.owner() == s)
            .count()
    }

    fn live(&mut self, s: u8) -> bool {
        self.g.regions().header.seat_fields[LEFT] & 1 << s == 0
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

    /// Asserts seat 3 still plays with everything it owned (`owned`), and
    /// the departure left no trace: no `Cease`, no `GameOver`, the bit clear.
    fn nothing_left(&mut self, from: usize, owned: usize) {
        assert!(self.live(3), "the dropped SeatLeaves keeps seat 3 in");
        assert_eq!(self.ceased(from), 0, "800.4a: nothing ceases");
        assert_eq!(self.owned_by(3), owned, "seat 3 keeps its cards");
        assert_eq!(self.flags() & TAIL_OWED, 0, "the tail-owed bit is clear");
        assert_eq!(self.flags() & GAME_OVER, 0, "the game goes on");
        assert!(self.rows(from, K::GameOver).is_empty());
    }

    /// Asserts seat 3 left: `SeatLeaves` alone in its batch, then the
    /// departure in later batches, nothing of seat 3's left.
    fn departed(&mut self, from: usize) {
        assert!(!self.live(3), "seat 3 left");
        assert_eq!(self.owned_by(3), 0, "800.4a: nothing of seat 3's is left");
        assert_eq!(self.flags() & TAIL_OWED, 0, "the tail-owed bit is clear");
        let leaves = self.rows(from, K::SeatLeaves);
        assert_eq!(leaves.len(), 1);
        let first = leaves[0].batch;
        let ceases: Vec<u16> = self
            .rows(from, K::ZoneMove)
            .iter()
            .filter(|e| e.cause == Cause::Cease as u8)
            .map(|e| e.batch)
            .collect();
        assert!(!ceases.is_empty());
        assert!(
            ceases.iter().all(|&b| b != first),
            "the 800.4a steps follow SeatLeaves' batch"
        );
    }
}

/// CR 104.3b, 800.4a (#423): "players can't lose the game" (qualifier
/// `LOST`) drops the `SeatLeaves` the lose-the-game op stages; seat 3 stays
/// in the game and nothing it owns ceases.
#[test]
fn a_dropped_loss_from_the_lose_game_op_ceases_nothing() {
    let mut w = W::new(5, 4);
    w.create(stub::NOBODY_LOSES, 0);
    let owned = w.owned_by(3);
    let from = w.lose(3);
    w.nothing_left(from, owned);
}

/// CR 104.3, 800.4a: with no replacement, the lose-the-game op's
/// `SeatLeaves` comes first and the departure follows in the same apply.
#[test]
fn a_loss_from_the_lose_game_op_departs_after_seat_leaves() {
    let mut w = W::new(6, 4);
    let from = w.lose(3);
    w.departed(from);
    assert_eq!(w.rows(from, K::SeatLeaves)[0].cause, 0, "cause LOSE");
    assert_eq!(w.flags() & GAME_OVER, 0, "three seats play on");
}

/// CR 104.2a, 800.4a: the lose-the-game op ends a duel: `GameOver` names
/// the seat that stays, after the departure.
#[test]
fn a_loss_from_the_lose_game_op_ends_a_duel() {
    let mut w = W::new(7, 2);
    let mut d = w.step();
    for _ in 0..200 {
        if d.kind == DecisionKind::Priority && d.seat == 0 && d.count > 1 {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    let target = decision(w.apply(&d, 1));
    let mut o = w.apply(&target, 1);
    let from = w.log.n;
    for _ in 0..8 {
        let Outcome::Decision(d) = o else { break };
        o = w.apply(&d, 0);
    }
    assert_eq!(o, Outcome::Over);
    let over = w.rows(from, K::GameOver);
    assert_eq!(over.len(), 1);
    assert_eq!(over[0].b, 1, "seat 0 wins");
    let leaves = w.rows(from, K::SeatLeaves);
    assert_eq!(leaves.len(), 1);
    assert!(
        over[0].batch > leaves[0].batch,
        "GameOver follows SeatLeaves"
    );
}

/// CR 104.3a: a concession cannot be stopped by "can't lose": with
/// `NOBODY_LOSES` in play seat 3 concedes and departs, `SeatLeaves` first.
#[test]
fn a_concession_cannot_be_dropped_by_a_loss_entry() {
    let mut w = W::new(8, 4);
    w.create(stub::NOBODY_LOSES, 0);
    w.step();
    let (r, from) = w.concede(3);
    assert!(r);
    w.departed(from);
    assert_eq!(w.rows(from, K::SeatLeaves)[0].cause, 1, "cause CONCEDE");
}

/// CR 800.4a (#423): an entry that drops every `SeatLeaves` whatever its
/// cause drops a concession's too; the departure then ceases nothing.
#[test]
fn a_dropped_concession_row_ceases_nothing() {
    let mut w = W::new(9, 4);
    w.create(stub::DROPS_ALL_LEAVES, 0);
    w.step();
    let owned = w.owned_by(3);
    let (r, from) = w.concede(3);
    assert!(r, "a batch was proposed");
    w.nothing_left(from, owned);
}

/// CR 800.4a: a departure batch for a seat that has nothing left to stage,
/// proposed while another seat's tail is still owed, is empty, not a capacity
/// stall; the other seat's rest is proposed by `leave_rest`.
#[test]
fn an_empty_batch_beside_an_owed_tail_is_not_a_stall() {
    let mut w = W::new(10, 4);
    w.step();
    // Seat 1 departs whole (its objects cease, the bit ends clear).
    let (r, _) = w.concede(1);
    assert!(r);
    assert_eq!(w.flags() & TAIL_OWED, 0);
    // Seat 0 has left and owes its tail.
    for ev in [
        Event::new(K::SeatLeaves, 0).with_b(1 << 0),
        Event::new(K::TailOwed, 0).with_b(1),
    ] {
        emit::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, &ev, &[]).unwrap();
    }
    assert_ne!(w.flags() & TAIL_OWED, 0);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
    // Seat 1's tail again: nothing of it is left.
    let waits = gx_core::control::leave::tail_batch(&mut cx, 1 << 1, (0, 0));
    assert_eq!(waits, Ok(false), "nothing staged is not a capacity stall");
}
