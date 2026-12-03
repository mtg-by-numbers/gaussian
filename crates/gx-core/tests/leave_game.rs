//! A player leaves the game (docs/hld/13-multiplayer.md "Leave", CR 800.4a):
//! one event batch through `act` that runs 800.4a's steps in rule order,
//! at four seats, from a concession (CR 104.3a, `control::game::leave`)
//! and from the `Sba` pass (704.5a); the last seat standing wins (104.2a)
//! and seats that all leave at once draw (104.4a), as a `GameOver` event
//! (D4, D21). Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::emit::leave_cause;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
/// Routine of a layer-2 "gain control of it" to the effect's controller.
const STEAL: u16 = 7;

/// Invented cards: a 2/2; routine [`STEAL`] gives control to its controller.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card != BEAR {
            return Face::default();
        }
        Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == STEAL && i == 0).then_some(Part {
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

static PROG: Cards = Cards;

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
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let mut o = w.step();
        for _ in 0..200 {
            match o {
                Outcome::Decision(d) if d.kind != DecisionKind::Priority => o = w.apply(&d, 0),
                _ => break,
            }
        }
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &gx_core::control::Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Seats `mask` concede (CR 104.3a) through `control::game::leave`.
    fn leave(&mut self, mask: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, Log, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        game::leave(&mut cx, mask).unwrap()
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts a bear into zone `z` owned by `owner`, its store controller `ctl`.
    fn create_in(&mut self, z: u8, owner: u8, ctl: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(BEAR as u32 | (owner as u32) << 24)
            .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(ctl);
        r
    }

    fn create(&mut self, owner: u8, ctl: u8) -> ObjRef {
        self.create_in(zone::battlefield(n4::N), owner, ctl, 0)
    }

    /// A resolved "gain control of `o`" effect controlled by `ctl` (613.1b).
    fn steal(&mut self, k: u32, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: STEAL,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    /// The layer-2 controller of `o` (D12).
    fn controller(&mut self, o: ObjRef) -> u8 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        gx_view::chars::get(&self.d.view(), o.slot as usize)
            .unwrap()
            .controller()
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }

    fn left(&mut self) -> u8 {
        self.g.regions().header.seat_fields[4]
    }
}

/// CR 800.4a at four seats: seat 1 concedes while it controls seat 2's
/// creature through a control effect, seat 3's creature it put onto the
/// battlefield, and its own creature. Its own objects cease to exist from
/// every zone; the control effect ends and seat 2's creature stays, under
/// seat 2; seat 3's creature is exiled (cause `Leave`). The store
/// controller has followed layer 2 first (`follow::sync` in the SBA hook,
/// B-F41), as in play. 800.4a's "then" is a batch boundary (B-F1): the
/// first batch holds `SeatLeaves`, every cease and `CeEnd`, and sets the
/// tail-owed bit (nothing is held back, #584); the second the exile.
#[test]
fn leave_runs_800_4a_steps_in_rule_order() {
    let mut w = W::new(11);
    let own = w.create(1, 1);
    let stolen = w.create(2, 2);
    w.steal(0, stolen, 1);
    let lent = w.create(3, 1);
    assert_eq!(w.controller(stolen), 1, "613.1b");
    let mut o = w.step();
    for _ in 0..8 {
        if w.g.slots[stolen.slot as usize].controller() == 1 {
            break;
        }
        let Outcome::Decision(d) = o else { break };
        o = w.apply(&d, 0);
    }
    assert_eq!(w.g.slots[stolen.slot as usize].controller(), 1, "synced");
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    assert!(w.leave(1 << 1));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.left(), 1 << 1);
    assert_eq!(w.zone(own), zone::NONE, "800.4a: owned objects cease");
    assert_eq!(w.zone(stolen), zone::battlefield(n4::N), "800.4a: returns");
    assert_eq!(w.controller(stolen), 2, "800.4a: the control effect ends");
    assert_eq!(w.zone(lent), zone::exile(n4::N), "800.4a: exiled");
    // Nothing seat 1 owned is left in any zone (13 "Invariants").
    let owned = (0..w.g.slots.len())
        .filter(|&i| w.g.slots[i].zone != zone::NONE && w.g.slots[i].owner() == 1)
        .count();
    assert_eq!(owned, 0);
    let kinds: Vec<(u8, u8, u16)> = w.log.ev[from..w.log.n]
        .iter()
        .filter(|e| {
            matches!(
                e.event_kind(),
                Some(K::SeatLeaves | K::ZoneMove | K::CeEnd | K::GameOver)
            )
        })
        .map(|e| (e.kind, e.cause, e.batch))
        .collect();
    assert_eq!(kinds[0].0, K::SeatLeaves as u8);
    let ceases = w
        .rows(from, K::ZoneMove)
        .filter(|e| e.cause == Cause::Cease as u8)
        .count();
    assert_eq!(ceases, 13, "twelve deck cards and one creature");
    let ce = kinds.iter().position(|&(k, _, _)| k == K::CeEnd as u8);
    assert_eq!(ce, Some(ceases + 1), "CeEnd after the first batch's ceases");
    // `SeatLeaves` is a batch of its own (#423); the departure's first
    // batch (the ceases and the `CeEnd`) follows it.
    let (first, second) = (kinds[1].2, kinds[ceases + 2].2);
    assert!(first > kinds[0].2, "the departure follows SeatLeaves");
    assert!(kinds[1..=ceases + 1].iter().all(|&(_, _, b)| b == first));
    assert!(second > first, "800.4a's then: a second batch");
    assert_eq!(kinds.len(), ceases + 3, "{kinds:?}");
    let exile = kinds
        .iter()
        .position(|&(k, c, _)| k == K::ZoneMove as u8 && c == Cause::Leave as u8);
    assert_eq!(exile, Some(ceases + 2), "the exile last");
    assert!(kinds[ceases + 2..].iter().all(|&(_, _, b)| b == second));
    assert_eq!(w.rows(from, K::GameOver).count(), 0, "three seats remain");
}

/// CR 800.4a: a spell a leaver owns on the stack ceases to exist; a card a
/// leaver controls on the stack but does not own is exiled.
#[test]
fn leave_clears_the_leavers_stack_objects() {
    let mut w = W::new(12);
    let mine = w.create_in(zone::stack(n4::N), 2, 2, 0);
    let borrowed = w.create_in(zone::stack(n4::N), 0, 2, 0);
    let armed = gx_alloc::check::arm();
    assert!(w.leave(1 << 2));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(mine), zone::NONE);
    assert_eq!(w.zone(borrowed), zone::exile(n4::N));
}

/// CR 104.2a, 104.3a: when three of four seats have conceded, the last
/// seat standing wins: `GameOver` names it, in the third leaver's batch.
/// A seat already gone, or any leave after the end, writes nothing.
#[test]
fn leave_last_seat_standing_wins() {
    let mut w = W::new(13);
    let armed = gx_alloc::check::arm();
    assert!(w.leave(1 << 0));
    assert!(w.leave(1 << 0 | 1 << 2));
    assert_eq!(armed.disarm(), 0);
    let from = w.log.n;
    assert!(w.leave(1 << 3));
    let over: Vec<u32> = w.rows(from, K::GameOver).map(|e| e.b).collect();
    assert_eq!(over, [1 << 1], "104.2a");
    assert_eq!(w.left(), 0b1101);
    assert!(!w.leave(1 << 1), "the game is over");
    assert!(matches!(w.step(), Outcome::Over));
}

/// CR 704.5a with 800.4a and 104.4a: all four seats at 0 life lose in one
/// `Sba` pass; the batch that follows the `SeatLeaves` batch is `GameOver`
/// alone, a draw (no winner), and their objects are kept (#468).
#[test]
fn leave_all_seats_at_once_is_a_draw() {
    let mut w = W::new(14);
    let bear = w.create(0, 0);
    for s in 0..4 {
        w.em(Event::lose_life(0, s, 20, 0));
    }
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(d) = w.step() else {
        panic!("no decision");
    };
    let o = w.apply(&d, 0);
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(o, Outcome::Over), "{o:?}");
    let over: Vec<u32> = w.rows(from, K::GameOver).map(|e| e.b).collect();
    assert_eq!(over, [0], "104.4a");
    assert_eq!(w.zone(bear), zone::battlefield(n4::N), "#468: kept");
    let ceased = w
        .rows(from, K::ZoneMove)
        .filter(|e| e.cause == Cause::Cease as u8)
        .count();
    assert_eq!(ceased, 0, "#468: GameOver alone");
    let leaves: Vec<Event> = w.rows(from, K::SeatLeaves).copied().collect();
    assert_eq!(leaves.len(), 4, "one SeatLeaves row per losing seat");
    for (s, ev) in leaves.iter().enumerate() {
        assert_eq!(ev.b, 1 << s);
        assert_eq!(ev.cause, leave_cause::LOSE);
        assert_eq!(ev.batch, leaves[0].batch, "704.3: one batch");
    }
    assert!(
        w.rows(from, K::GameOver).all(|e| e.batch > leaves[0].batch),
        "the departure tail's batch (F23)"
    );
}

/// CR 704.5a with 800.4a: one seat at 0 life loses in the `Sba` pass; a
/// creature it owns that the same pass would destroy ceases to exist
/// instead, and the game goes on with three seats and no `GameOver`.
#[test]
fn leave_from_the_sba_pass_keeps_three_seats() {
    let mut w = W::new(15);
    let bear = w.create(3, 3);
    w.em(Event::new(K::MarkDamage, 0).with_a(bear.to_u32()).with_c(2));
    w.em(Event::lose_life(0, 3, 20, 0));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(d) = w.step() else {
        panic!("no decision");
    };
    let o = w.apply(&d, 0);
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(o, Outcome::Decision(_)), "{o:?}");
    assert_eq!(w.left(), 1 << 3);
    assert_eq!(w.zone(bear), zone::NONE, "800.4a, not 704.5g");
    assert_eq!(w.rows(from, K::GameOver).count(), 0);
}

/// 13 "Split departure" (CR 800.4a): a seat that owns more objects than one
/// staged batch holds (370 library cards against S/2 = 320 rows) leaves in
/// several batches, in 800.4a's order: `SeatLeaves` and owned objects first,
/// more owned objects next, the control effect ends with all but one of
/// them, and the batch that ceases the last exiles the creature it
/// controls (800.4a's "then", B-F1). Nothing it owns
/// is left, and the whole runs inside the one `leave` call.
#[test]
fn leave_splits_a_large_departure_across_batches() {
    let mut w = W::new(13);
    w.next = 100;
    for _ in 0..370 {
        w.create_in(zone::library(1), 1, 1, 0);
    }
    let own = w.create(1, 1);
    let stolen = w.create(2, 2);
    w.steal(0, stolen, 1);
    let lent = w.create(3, 1);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    assert!(w.leave(1 << 1));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.left(), 1 << 1);
    assert_eq!(w.zone(own), zone::NONE);
    assert_eq!(w.zone(lent), zone::exile(n4::N), "800.4a: exiled");
    assert_eq!(w.controller(stolen), 2, "800.4a: the control effect ends");
    let owned = (0..w.g.slots.len())
        .filter(|&i| w.g.slots[i].zone != zone::NONE && w.g.slots[i].owner() == 1)
        .count();
    assert_eq!(owned, 0, "13 Invariants: nothing a leaver owns is left");
    let rows: Vec<(u8, u8, u16)> = w.log.ev[from..w.log.n]
        .iter()
        .filter(|e| matches!(e.event_kind(), Some(K::SeatLeaves | K::ZoneMove | K::CeEnd)))
        .map(|e| (e.kind, e.cause, e.batch))
        .collect();
    let first = rows[0].2;
    let last = rows.last().unwrap().2;
    assert!(last > first, "more than one batch: {first} {last}");
    assert_eq!(w.rows(from, K::SeatLeaves).count(), 1);
    assert_eq!(rows[0].0, K::SeatLeaves as u8);
    let ce = rows
        .iter()
        .position(|&(k, _, _)| k == K::CeEnd as u8)
        .unwrap();
    assert!(rows[ce].2 < last, "CeEnd before the last batch (B-F1)");
    assert!(
        rows[..ce]
            .iter()
            .all(|&(k, c, _)| k == K::SeatLeaves as u8 || c == Cause::Cease as u8),
        "every cease but the held card before the control effect ends"
    );
    let ex = rows
        .iter()
        .position(|&(k, c, _)| k == K::ZoneMove as u8 && c == Cause::Leave as u8)
        .unwrap();
    assert!(ex > ce, "the exile after CeEnd");
    assert_eq!(rows[ex].2, last, "the exile in the last batch");
    for &(_, _, b) in &rows {
        assert!(b >= first && b <= last);
    }
}

/// CR 104.3a, 800.4a, 117.5 (REVIEW-main-c078104 F27): the priority holder
/// concedes while its priority decision is pending. The decision is
/// withdrawn, the next live seat in turn order gets priority, and CR 117.5's
/// state-based actions run before it does (704.5g: a creature with lethal
/// damage is destroyed), rather than the left seat's decision staying pending
/// with the loop-done flag still set.
#[test]
fn a_conceding_holder_gives_priority_on_after_the_sba_check() {
    let mut w = W::new(21);
    let Outcome::Decision(d) = w.step() else {
        panic!("no decision");
    };
    assert_eq!(d.kind, DecisionKind::Priority);
    let bear = w.create(2, 2);
    w.em(Event::new(K::MarkDamage, 0).with_a(bear.to_u32()).with_c(2));
    assert!(w.leave(1 << d.answerer));
    let armed = gx_alloc::check::arm();
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(e) = o else {
        panic!("{o:?}");
    };
    assert_eq!(e.kind, DecisionKind::Priority);
    assert_ne!(e.answerer, d.answerer, "the left seat is asked nothing");
    assert_eq!(w.zone(bear), zone::graveyard(2), "704.5g ran first");
}

/// A delayed record for `ctl` that can trigger until turn `expires`.
fn delayed(w: &mut W, ctl: u8, expires: u16) -> usize {
    let rec = gx_state::store::d08_triggers::Delayed {
        source: ObjRef::NONE.to_u32(),
        named_lki: gx_state::event::emit::NO_LKI,
        expires,
        kind: K::GainLife as u8,
        controller: ctl,
        ..gx_state::store::d08_triggers::Delayed::ZERO
    };
    let used = |w: &W| -> Vec<usize> {
        (0..w.g.delayed.len())
            .filter(|&i| w.g.delayed_free[i / 32] & (1 << (i % 32)) == 0)
            .collect()
    };
    let before = used(w);
    gx_core::trigger::delay::<Full, Log, St>(&mut w.g, &mut w.d, &mut *w.log, &rec, 0).unwrap();
    *used(w).iter().find(|i| !before.contains(i)).unwrap()
}

fn delayed_live(w: &W, row: usize) -> bool {
    w.g.delayed_free[row / 32] & (1 << (row % 32)) == 0
}

/// CR 800.4a, 08 "Lifetimes" (REVIEW-main-c078104 F27 (b)): a delayed
/// record a leaver controls ends in its departure batch (`DelayedEnd`);
/// another seat's stays.
#[test]
fn leave_ends_the_leavers_delayed_records() {
    let mut w = W::new(14);
    let mine = delayed(&mut w, 2, 0xFFFF);
    let theirs = delayed(&mut w, 3, 0xFFFF);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    assert!(w.leave(1 << 2));
    assert_eq!(armed.disarm(), 0);
    assert!(!delayed_live(&w, mine), "800.4a: the leaver's record ends");
    assert!(delayed_live(&w, theirs));
    assert_eq!(w.rows(from, K::DelayedEnd).count(), 1);
}

/// 08 "Lifetimes", CR 514.2 (REVIEW-main-c078104 F27 (b)): a delayed
/// record whose `expires` turn is this one ends at this turn's cleanup;
/// one with no expiry (0xFFFF) and one for a later turn stay.
#[test]
fn cleanup_ends_expired_delayed_records() {
    let mut w = W::new(15);
    let turn = w.g.turn_plan.turn_no;
    let now = delayed(&mut w, 0, turn as u16);
    let later = delayed(&mut w, 0, turn as u16 + 1);
    let never = delayed(&mut w, 0, 0xFFFF);
    let armed = gx_alloc::check::arm();
    let mut o = w.step();
    for _ in 0..400 {
        if w.g.turn_plan.turn_no != turn {
            break;
        }
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        o = w.apply(&d, 0);
    }
    assert_eq!(armed.disarm(), 0);
    assert_ne!(w.g.turn_plan.turn_no, turn, "the turn ended");
    assert!(!delayed_live(&w, now), "expired at the cleanup");
    assert!(delayed_live(&w, later));
    assert!(delayed_live(&w, never));
}
