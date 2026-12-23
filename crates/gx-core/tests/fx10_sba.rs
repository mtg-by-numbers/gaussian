//! Fixes on the `Sba` pass and the `Priority` loop
//! (docs/hld/09-sba.md "Algorithms"; CR 117.5, 704.3, 704.5j, 800.4a,
//! 903.9a). Four seats, Commander. Invented cards only. Every engine call
//! that is measured runs armed with zero allocations.
//!
//! - A pass that performs nothing (a declined commander return) does
//!   not leave the quiet mark behind, so a legendary land played after it
//!   is checked before its player gets priority again (CR 117.5, 704.3).
//! - Two legends a departure hands back together are chosen once, and
//!   their store controller follows (CR 704.5j, 800.4a, 613.1b).
//! - A pending legend whose group a departure shrank to one member is
//!   not a one-option choice (CR 704.5j).
//! - A kept legend a departure hands back is still chosen by its
//!   owner, by the next pass (CR 704.3, 704.5j, 800.4a).
//! - #503: a concession at the cleanup's commander offer keeps the
//!   514.3a check after it (CR 514.3a, 704.3, 800.4a).

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, designation, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};

type St = n4::Store;
const N: usize = n4::N;

const BEAR: u16 = 101;
const LEGEND: u16 = 103;
/// An Aura with "enchant creature".
const AURA: u16 = 106;
/// A legendary land.
const SHRINE: u16 = 107;
/// Routine of a layer-2 "gain control of it" to the effect's controller.
const STEAL: u16 = 7;

/// Invented cards: a 2/2, a legendary 2/2, an Aura and a legendary land;
/// routine [`STEAL`] gives control of its object to the effect's controller.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, supertypes, power, toughness) = match card {
            BEAR => (1 << 3, 0, 2, 2),
            LEGEND => (1 << 3, 1 << 1, 2, 2),
            SHRINE => (1 << 8, 1 << 1, 0, 0),
            AURA => {
                return Face {
                    types: 1 << 5,
                    attach: gx_view::ce::part::attach::AURA,
                    enchant: 1 << 3,
                    name: card as u32,
                    ..Face::default()
                };
            }
            _ => return Face::default(),
        };
        Face {
            types,
            supertypes,
            power,
            toughness,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == STEAL && i == 0).then_some(Part {
            ext: 0,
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
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

struct W {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

impl W {
    /// A Commander game (format row 0) at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 600,
        };
        let decks: Vec<&[u16]> = (0..N).map(|_| &DECK[..]).collect();
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap()
        });
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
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

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// Passes priority (entry 0) up to the next decision the `Sba` frame
    /// poses.
    fn pass_to_sba_choice(&mut self) -> Decision {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let o = self.apply(&d, 0);
        match self.until(o, |w, d| w.posing(d) == Some(FrameKind::Sba)) {
            Outcome::Decision(d) => d,
            other => panic!("{other:?}"),
        }
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` into zone `to`, owned (and, on the battlefield,
    /// controlled) by `owner`.
    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put(card, owner, zone::battlefield(N))
    }

    /// A creature of `owner` marked as its commander 0, put into its
    /// graveyard: the 903.9a return is pending (09).
    fn dead_commander(&mut self, owner: u8) -> ObjRef {
        let c = self.create(BEAR, owner);
        self.em(Event::new(K::Designate, 0)
            .with_a(c.to_u32())
            .with_c(u32::from(designation::COMMANDER) | 1 << 8));
        self.em(Event::zone_move(
            0,
            c.to_u32(),
            pack_dest(zone::graveyard(owner as usize), Pos::Top),
            Cause::Sba,
        ))
    }

    /// A resolved "gain control of `o`" effect (record `k`) controlled by `ctl`.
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
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// The store controller (the one `follow::sync` keeps up with layer 2).
    fn ctl(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].controller()
    }

    fn active(&mut self) -> u8 {
        step::active(&mut *self.g)
    }

    fn leave(&mut self, seat: u8) {
        assert!(self.with(|cx| game::leave(cx, 1 << seat).unwrap()));
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 117.5, 704.3, 704.5j, 116.3, 903.9a. A commander's
/// return is declined at the first check of the active seat's main phase:
/// that pass performs nothing and marks the `Priority` frame quiet. The
/// active seat then plays a second legendary land of one name: the check
/// before its next priority finds the pair and asks which to keep. Before
/// the fix the handler wrote its stale flags byte back over the cleared
/// mark, and the check was skipped for the rest of the round.
#[test]
fn a_land_played_after_a_quiet_pass_is_checked() {
    let mut w = W::new(41);
    let o = w.step();
    // The last seat's priority in a draw step: its pass ends the step and
    // the next is the active seat's precombat main phase.
    let o = w.until(o, |w, d| {
        let a = w.active();
        d.kind == DecisionKind::Priority
            && w.g.turn_plan.cursor == step::id::DRAW
            && d.seat == (a + N as u8 - 1) % N as u8
    });
    let last = decision(o);
    let a = w.active();
    let owner = (a + 1) % N as u8;
    let first = w.create(SHRINE, a);
    let second = w.put(SHRINE, a, zone::hand(a as usize));
    w.dead_commander(owner);
    let armed = gx_alloc::check::arm();
    let offer = decision(w.apply(&last, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.turn_plan.cursor, step::id::MAIN1);
    assert_eq!(w.posing(&offer), Some(FrameKind::Sba), "903.9a offer");
    assert_eq!(
        (offer.seat, offer.kind, offer.count),
        (owner, DecisionKind::Choose, 2)
    );
    // CHOOSE | 0: it stays in the graveyard; the pass performs nothing.
    let armed = gx_alloc::check::arm();
    let p = decision(w.apply(&offer, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((p.seat, p.kind), (a, DecisionKind::Priority));
    assert!(p.count >= 2, "pass and the land");
    // Entry 1: the first land in hand (canonical order, CR 116.2a).
    let armed = gx_alloc::check::arm();
    let next = decision(w.apply(&p, 1));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(second), zone::battlefield(N), "305.1: played");
    assert_eq!(w.posing(&next), Some(FrameKind::Sba), "117.5: checked");
    assert_eq!(
        (next.seat, next.kind, next.count),
        (a, DecisionKind::Choose, 2),
        "704.5j"
    );
    let armed = gx_alloc::check::arm();
    let after = decision(w.apply(&next, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((after.seat, after.kind), (a, DecisionKind::Priority));
    assert_eq!(w.zone(first), zone::battlefield(N), "kept");
    assert_eq!(w.zone(second), zone::graveyard(a as usize), "704.5j");
}

/// CR 704.5j, 800.4a, 613.1b. Seat 2 controls two of seat
/// 1's legends of one name and concedes at its 704.5j choice: both return
/// to seat 1 together. Seat 1 is asked once; its answer ends the choice,
/// the other legend goes to the graveyard and the store controller follows
/// layer 2. Before the fix the pending set did not change (both bits
/// stayed), the store controller was not synced, and the next entry put
/// the kept legend back in the set and asked seat 1 again.
#[test]
fn two_stolen_legends_returned_together_are_chosen_once() {
    let mut w = W::new(42);
    let one = w.create(LEGEND, 1);
    let two = w.create(LEGEND, 1);
    w.steal(0, one, 2);
    w.steal(1, two, 2);
    let armed = gx_alloc::check::arm();
    let d = w.pass_to_sba_choice();
    assert_eq!((d.seat, d.kind, d.count), (2, DecisionKind::Choose, 2));
    w.leave(2);
    let e = decision(w.step());
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.posing(&e), Some(FrameKind::Sba));
    assert_eq!(
        (e.seat, e.kind, e.count),
        (1, DecisionKind::Choose, 2),
        "704.5j"
    );
    let ctl = (w.ctl(one), w.ctl(two));
    let armed = gx_alloc::check::arm();
    let next = decision(w.apply(&e, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        (next.seat, next.kind),
        (1, DecisionKind::Priority),
        "asked once"
    );
    assert_eq!(ctl, (1, 1), "613.1b: the store followed at the choice");
    assert_eq!(w.zone(one), zone::battlefield(N), "kept");
    assert_eq!(w.zone(two), zone::graveyard(1), "704.5j");
}

/// CR 704.5j, 800.4a. Seat 1 controls its own legend and
/// seat 2's of the same name, and is asked which to keep. Seat 2 concedes
/// first: its legend ceases, so seat 1 controls one legend of that name
/// and there is nothing to choose. Before the fix seat 1 was asked again
/// with one option.
#[test]
fn a_group_a_departure_shrinks_to_one_is_not_a_choice() {
    let mut w = W::new(43);
    let own = w.create(LEGEND, 1);
    let theirs = w.create(LEGEND, 2);
    w.steal(0, theirs, 1);
    let armed = gx_alloc::check::arm();
    let d = w.pass_to_sba_choice();
    assert_eq!((d.seat, d.kind, d.count), (1, DecisionKind::Choose, 2));
    w.leave(2);
    let next = decision(w.step());
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(theirs), zone::NONE, "800.4a: it ceased");
    assert_eq!(next.kind, DecisionKind::Priority, "no one-option choice");
    assert_eq!(w.zone(own), zone::battlefield(N), "alone: it stays");
}

/// A decided group; CR 704.5j, 800.4a, 903.9a. Seat 1
/// keeps seat 2's legend over its own; then seat 2 concedes at its
/// commander offer in the same pass. The kept legend ceases, seat 1's own
/// is alone, and nothing is asked again. Before the fix seat 1 was asked
/// with one option, the group looking undecided once its keeper was gone.
#[test]
fn a_group_whose_kept_legend_leaves_is_not_asked_again() {
    let mut w = W::new(44);
    let own = w.create(LEGEND, 1);
    let theirs = w.create(LEGEND, 2);
    w.steal(0, theirs, 1);
    w.dead_commander(2);
    let armed = gx_alloc::check::arm();
    let d = w.pass_to_sba_choice();
    assert_eq!((d.seat, d.kind, d.count), (1, DecisionKind::Choose, 2));
    // Entry 1: the second member by slot, seat 2's legend.
    let offer = decision(w.apply(&d, 1));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.posing(&offer), Some(FrameKind::Sba));
    assert_eq!(
        (offer.seat, offer.kind),
        (2, DecisionKind::Choose),
        "903.9a"
    );
    w.leave(2);
    let armed = gx_alloc::check::arm();
    let next = decision(w.step());
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(theirs), zone::NONE, "800.4a: it ceased");
    assert_eq!(next.kind, DecisionKind::Priority, "no one-option choice");
    assert_eq!(w.zone(own), zone::battlefield(N), "alone: it stays");
}

/// CR 704.3, 704.5j, 800.4a, 903.9a. Seat 2 keeps seat 1's
/// stolen legend over its own, then concedes at its commander offer in the
/// same pass: the kept legend returns to seat 1, which holds a third of
/// that name. The pass that was open does not see the new pair (the kept
/// legend's bit was cleared), but the departure clears the `Priority`
/// frame's quiet mark and the next pass asks seat 1, once.
#[test]
fn a_kept_legend_returned_by_a_departure_is_chosen_by_the_next_pass() {
    let mut w = W::new(45);
    let stolen = w.create(LEGEND, 1);
    w.steal(0, stolen, 2);
    let theirs = w.create(LEGEND, 2);
    let held = w.create(LEGEND, 1);
    w.dead_commander(2);
    let armed = gx_alloc::check::arm();
    let d = w.pass_to_sba_choice();
    assert_eq!((d.seat, d.kind, d.count), (2, DecisionKind::Choose, 2));
    // Entry 0: the first member by slot, the stolen legend.
    let offer = decision(w.apply(&d, 0));
    assert_eq!(
        (offer.seat, offer.kind),
        (2, DecisionKind::Choose),
        "903.9a"
    );
    w.leave(2);
    let e = decision(w.step());
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(theirs), zone::NONE, "800.4a: it ceased");
    assert_eq!(w.zone(stolen), zone::battlefield(N), "800.4a: it returned");
    assert_eq!(w.posing(&e), Some(FrameKind::Sba), "704.5j");
    assert_eq!((e.seat, e.kind, e.count), (1, DecisionKind::Choose, 2));
    let armed = gx_alloc::check::arm();
    let next = decision(w.apply(&e, 0));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next.kind, DecisionKind::Priority, "asked once");
    assert_eq!(w.zone(stolen), zone::battlefield(N), "kept");
    assert_eq!(w.zone(held), zone::graveyard(1), "704.5j");
}

/// Issue 386, in the cleanup; CR 514.3a, 704.3, 704.5m,
/// 800.4a, 903.9a. A commander dies as the end step ends; the cleanup's
/// 514.3a check offers its return. Its owner concedes at the offer: the
/// departure leaves another seat's Aura on nothing, so the cleanup's check
/// after it puts the Aura into its owner's graveyard and the active seat
/// receives priority in the cleanup (514.3a). The departure marks the
/// cleanup's `Step` frame (`sba` 2), so the check runs again after the
/// emptied pass pops (#503).
#[test]
fn a_concession_at_a_cleanup_offer_keeps_the_next_check() {
    let mut w = W::new(46);
    let o = w.step();
    let o = w.until(o, |w, d| {
        let a = w.active();
        d.kind == DecisionKind::Priority
            && w.g.turn_plan.cursor == step::id::END
            && d.seat == (a + N as u8 - 1) % N as u8
    });
    let last = decision(o);
    let a = w.active();
    let (owner, other) = ((a + 1) % N as u8, (a + 2) % N as u8);
    let host = w.create(BEAR, owner);
    let aura = w.create(AURA, other);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    w.dead_commander(owner);
    let o = w.apply(&last, 0);
    // Discards to hand size (514.1) answer entry 0.
    let offer = decision(w.until(o, |w, d| w.posing(d) == Some(FrameKind::Sba)));
    assert_eq!(w.g.turn_plan.cursor, step::id::CLEANUP);
    assert_eq!(
        (offer.seat, offer.kind),
        (owner, DecisionKind::Choose),
        "903.9a"
    );
    w.leave(owner);
    let armed = gx_alloc::check::arm();
    let next = decision(w.step());
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(host), zone::NONE, "800.4a");
    assert_eq!(
        w.g.turn_plan.cursor,
        step::id::CLEANUP,
        "514.3a: priority in the cleanup"
    );
    assert_eq!((next.seat, next.kind), (a, DecisionKind::Priority));
    assert_eq!(
        w.zone(aura),
        zone::graveyard(other as usize),
        "704.5m in the cleanup"
    );
}

/// CR 704.5j. A legend group whose members are the two highest used slots
/// is still found and offered, and keeping the last slot keeps it (the
/// walk's bound is the slot high-water mark, so an off-by-one drops it).
#[test]
fn a_legend_group_in_the_highest_slots_is_offered() {
    let mut w = W::new(45);
    let low = w.create(LEGEND, 1);
    let high_a = w.create(LEGEND, 1);
    let high_b = w.create(LEGEND, 1);
    let d = w.pass_to_sba_choice();
    assert_eq!((d.seat, d.kind, d.count), (1, DecisionKind::Choose, 3));
    // CHOOSE | 2: the last slot is kept.
    let next = decision(w.apply(&d, 2));
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.zone(high_b), zone::battlefield(N), "kept");
    assert_eq!(w.zone(low), zone::graveyard(1), "704.5j");
    assert_eq!(w.zone(high_a), zone::graveyard(1), "704.5j");
}
