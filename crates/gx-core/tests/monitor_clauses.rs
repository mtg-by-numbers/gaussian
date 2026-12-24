//! The rules monitors' clauses on a store broken from outside the engine
//! (`control::monitor::position`; docs/hld/00-invariants.md, "Rules monitors").
//! `gx-scenario`'s `tests/monitors.rs` shows the clauses a registered wrong
//! engine reaches through the hook. No registered wrong engine reaches most of
//! the ones here (the poison and empty-library losses are in both), so each
//! gets a position the real engine made and one direct store write that no
//! event carried. The unbroken position breaks nothing.
//! Also: the loss clauses without a fresh index of replacements, the two
//! counted skips, the Aura test's type condition and a seat number past the
//! seat mask.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::monitor::{self, EVERY, Id};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::mutant::monitor::MEM;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::derive::{ViewId, fresh_by_mask};
use gx_view::repl_index::stub;
use gx_view::sba_cand::counter;
use gx_view::sba_cand::ty::{CREATURE, ENCHANTMENT, PLANESWALKER};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const WALKER: u16 = 102;
const AURA: u16 = 103;
/// A creature whose face names the Aura attachment kind but is no enchantment.
const SHELL: u16 = 104;

/// Invented cards: ids below 100 are lands; the stub ids are 2/2 creatures.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt, kind) = match card {
            WALKER => (PLANESWALKER, 0, 0),
            AURA => (ENCHANTMENT, 0, attach::AURA),
            SHELL => (CREATURE, 2, attach::AURA),
            c if c < 100 => (1, 0, 0),
            _ => (CREATURE, 2, 0),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            attach: kind,
            enchant: CREATURE,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

struct Log;

impl FullLog for Log {
    fn append(&mut self, _ev: &Event) {}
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

/// One thing a monitor noted: the id's name, its clause and the detail.
type Noted = (&'static str, u8, u32);

/// The objects of the position every case starts from.
#[derive(Clone, Copy)]
struct Objs {
    /// A creature of the active seat's.
    mine: ObjRef,
    /// A creature of the next seat's.
    theirs: ObjRef,
    /// A planeswalker with loyalty counters.
    walker: ObjRef,
    /// An Aura attached to `mine`.
    aura: ObjRef,
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at a priority decision the real engine posed, with
    /// `more` created beside the usual objects, and that decision.
    fn new(seed: u64, more: &[u16]) -> (W, Objs, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &PROG, &mut *w.x);
            let mut log = Log;
            let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start(&mut cx, &setup).unwrap();
        }
        let first = w.priority(None);
        let active = gx_core::control::step::active(&mut *w.g);
        let objs = Objs {
            mine: w.create(BEAR, active),
            theirs: w.create(BEAR, (active + 1) % 4),
            walker: w.create(WALKER, active),
            aura: w.create(AURA, active),
        };
        let loyal = Event::new(K::AddCounters, 0)
            .with_a(objs.walker.to_u32())
            .with_c(u32::from(counter::LOYALTY) | 3 << 8);
        w.em(loyal);
        let worn = Event::new(K::Attach, 0)
            .with_a(objs.aura.to_u32())
            .with_b(objs.mine.to_u32());
        w.em(worn);
        for &card in more {
            w.create(card, active);
        }
        // Every seat passes once: the engine runs its own checks on what was made.
        let mut d = first;
        for _ in 0..4 {
            d = w.priority(Some(d));
        }
        (w, objs, d)
    }

    /// The next priority decision: after answer 0 of `after`, or the first.
    fn priority(&mut self, after: Option<Decision>) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        let mut o = match after {
            Some(a) => apply::<Full, dyn FullLog, St, StoreRng>(g, d, &mut Log, &mut env, a.tag, 0),
            None => step::<Full, dyn FullLog, St, StoreRng>(g, d, &mut Log, &mut env),
        };
        for _ in 0..2000 {
            match o {
                Ok(Outcome::Decision(dec)) if dec.kind == DecisionKind::Priority => return dec,
                Ok(Outcome::Decision(dec)) => {
                    o = apply::<Full, dyn FullLog, St, StoreRng>(g, d, &mut Log, &mut env, dec.tag, 0);
                }
                other => panic!("no priority: {other:?}"),
            }
        }
        panic!("no priority")
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Log, &ev, &[]).unwrap()
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, u32::from(slot), to, Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }

    /// Pulls view `v` as the engine does.
    fn pull(&mut self, v: ViewId) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut log = Log;
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        cx.pull(v).unwrap();
    }

    /// What the monitors note of this position at decision `d` with legal list `codes`.
    fn notes(&self, d: &Decision, codes: &[u32]) -> Vec<Noted> {
        let mut out = Vec::new();
        let mut mem = [0u32; MEM];
        monitor::position(
            (&self.g.regions_ref(), &*self.d, &PROG),
            (Some(d), Some(codes)),
            &mut mem,
            EVERY,
            |id: Id, what, detail| out.push((id.name(), what, detail)),
        );
        out
    }

    /// The list positions of the battlefield's objects.
    fn field(&self) -> Vec<usize> {
        let r = self.g.regions_ref();
        let listed = zone::segment(r.order, r.zones, r.index, zone::battlefield(n4::N));
        let at = |s: &u16| r.order.iter().position(|o| o == s).expect("listed");
        listed.iter().map(at).collect()
    }
}

/// The ids that only report (`gx-scenario`'s `tests/monitors.rs` holds the same list).
const REPORT: &[&str] = &["R-OFF-3", "R-TRG-1", "R-CAP-1a", "R-MON-1", "R-MON-2"];

fn blocking(notes: &[Noted]) -> Vec<Noted> {
    let keep = |n: &&Noted| !REPORT.contains(&n.0);
    notes.iter().filter(keep).copied().collect()
}

fn has(notes: &[Noted], id: &str, what: u8) -> bool {
    notes.iter().any(|n| n.0 == id && n.1 == what)
}

/// One break: the clause it must trip, and the store write.
type Break = (&'static str, u8, fn(&mut W, Objs));

fn slot(w: &mut W, o: ObjRef) -> &mut gx_state::store::d01_store_identity_zones::Slot {
    &mut w.g.slots[usize::from(o.slot)]
}

const BREAKS: &[Break] = &[
    // A zone list names a slot the store does not have.
    ("R-ZON-1", 1, |w, _| {
        let at = w.field()[0];
        w.g.order[at] = u16::MAX;
    }),
    // A zone list names an object whose record says another zone.
    ("R-ZON-1", 2, |w, o| slot(w, o.theirs).zone = zone::exile(n4::N)),
    // A zone list names one object twice.
    ("R-ZON-1", 3, |w, _| {
        let at = w.field();
        w.g.order[at[1]] = w.g.order[at[0]];
    }),
    // A live object is in no list.
    ("R-ZON-1", 4, |w, _| {
        let i = usize::from(w.next);
        w.g.free[i / 32] &= !(1 << (i % 32));
        w.g.slots[i].zone = zone::battlefield(n4::N);
    }),
    // CR 704.5i: a planeswalker with no loyalty stays.
    ("R-SBA-1", 3, |w, o| {
        let s = slot(w, o.walker);
        (s.counters_0, s.counters_1, s.counters_2) = (0, 0, 0);
    }),
    // CR 704.5c: a seat with ten poison counters plays on.
    ("R-SBA-1", 8, |w, _| w.g.seats[2].poison = 10),
    // CR 704.5b: a seat that drew from an empty library plays on.
    ("R-SBA-1", 9, |w, _| w.g.seats[2].flags |= zone::DREW_EMPTY),
    // An object of a seat the game does not have (and past the seat mask's eight bits).
    ("R-DOM-1", 1, |w, o| slot(w, o.theirs).set_owner(9)),
    ("R-DOM-1", 1, |w, o| slot(w, o.theirs).set_controller(15)),
    // Marked damage, and a counter count, that wrapped below zero.
    ("R-DOM-1", 2, |w, o| slot(w, o.theirs).damage = 0x8000),
    ("R-DOM-1", 3, |w, o| slot(w, o.theirs).counters_0 |= 0x8000_0000),
    // A timestamp the game has not handed out yet.
    ("R-DOM-1", 4, |w, o| {
        slot(w, o.theirs).timestamp = w.g.header.next_ts + 1;
    }),
    // An attachment to an object that is no longer there.
    ("R-DOM-1", 5, |w, o| {
        let gone = ObjRef {
            slot: o.theirs.slot,
            incarnation: o.theirs.incarnation.wrapping_add(1),
        };
        slot(w, o.aura).attached = gone.to_u32();
    }),
    // CR 506.4: a blocker of the active seat's.
    ("R-CMB-1", 3, |w, o| slot(w, o.mine).status |= status::BLOCKING),
    // CR 704.5m: an Aura attached to nothing (the clause the type condition narrows).
    ("R-SBA-1", 4, |w, o| slot(w, o.aura).attached = ObjRef::NONE.to_u32()),
];

#[test]
fn the_real_position_breaks_nothing_and_each_store_break_trips_its_clause() {
    for (k, &(id, what, wreck)) in BREAKS.iter().enumerate() {
        let (mut w, objs, d) = W::new(40 + k as u64, &[]);
        assert!(fresh_by_mask(&*w.d, ViewId::Chars), "chars is fresh here");
        let real = w.notes(&d, &[1, 2]);
        assert!(blocking(&real).is_empty(), "the real position: {real:?}");
        wreck(&mut w, objs);
        let found = w.notes(&d, &[1, 2]);
        assert!(has(&found, id, what), "break {k}: no {id}/{what} in {found:?}");
    }
}

/// A question with no answer, whatever it asks.
#[test]
fn a_question_without_an_answer_is_seen() {
    let (w, _, d) = W::new(71, &[]);
    let empty = Decision { count: 0, ..d };
    assert!(!has(&w.notes(&d, &[7]), "R-OFF-4", 1));
    assert!(has(&w.notes(&empty, &[]), "R-OFF-4", 1));
}

/// A legal list that holds one answer twice.
#[test]
fn a_repeated_answer_is_seen() {
    let (w, _, d) = W::new(70, &[]);
    assert!(blocking(&w.notes(&d, &[7, 8, 9])).is_empty());
    assert!(has(&w.notes(&d, &[7, 8, 7]), "R-OFF-4", 2));
}

/// CR 704.5m, 303.4: only an enchantment is an Aura, as the engine's own
/// candidate test reads it: a creature whose face names the attachment kind
/// and that is attached to nothing is not a finding.
#[test]
fn an_unattached_non_enchantment_is_no_aura() {
    let (w, _, d) = W::new(71, &[SHELL]);
    let real = w.notes(&d, &[1, 2]);
    assert!(blocking(&real).is_empty(), "{real:?}");
}

/// The engine reads the index of replacements only for a loss it saw, so the
/// index is stale at most checks. A loss the engine missed is then a finding
/// when no object could drop one; with one that could, it is the counted skip.
#[test]
fn a_missed_loss_is_seen_without_a_fresh_index_of_replacements() {
    for (keeper, want) in [(None, ("R-SBA-1", 8)), (Some(stub::NOBODY_LOSES), ("R-MON-2", 1))] {
        let more: &[u16] = keeper.as_slice();
        let (mut w, _, d) = W::new(72, more);
        // An event that touches no characteristic leaves the index stale and chars fresh.
        w.em(Event::lose_life(0, 1, 1, 0));
        w.pull(ViewId::Chars);
        assert!(fresh_by_mask(&*w.d, ViewId::Chars));
        assert!(!fresh_by_mask(&*w.d, ViewId::ReplIndex), "the index is stale");
        assert!(blocking(&w.notes(&d, &[1, 2])).is_empty());
        w.g.seats[2].poison = 10;
        let found = w.notes(&d, &[1, 2]);
        assert!(has(&found, want.0, want.1), "{keeper:?}: {found:?}");
        assert_eq!(has(&found, "R-SBA-1", 8), keeper.is_none(), "{found:?}");
        // With the index fresh the answer is the index's own: the seat cannot lose, or it can.
        w.pull(ViewId::ReplIndex);
        let found = w.notes(&d, &[1, 2]);
        assert!(!has(&found, "R-MON-2", 1), "{found:?}");
        assert_eq!(has(&found, "R-SBA-1", 8), keeper.is_none(), "{found:?}");
    }
}

/// A priority check that cannot read fresh characteristics says so, and the
/// loss clauses then cannot rule a dropped loss out either.
#[test]
fn a_check_without_fresh_characteristics_is_counted() {
    let (mut w, objs, d) = W::new(73, &[]);
    assert!(!has(&w.notes(&d, &[1, 2]), "R-MON-1", 1));
    let _ = w.create(BEAR, 0);
    assert!(!fresh_by_mask(&*w.d, ViewId::Chars), "a new object stales chars");
    slot(&mut w, objs.mine).status |= status::BLOCKING;
    w.g.seats[2].poison = 10;
    let found = w.notes(&d, &[1, 2]);
    assert!(has(&found, "R-MON-1", 1), "{found:?}");
    assert!(has(&found, "R-MON-2", 1), "{found:?}");
    assert!(!has(&found, "R-CMB-1", 3), "the skipped clause: {found:?}");
}

/// `R-CAP-1a` is what the call it follows approximated: a count an earlier game
/// left in the same `Env` is not this call's.
#[test]
fn an_approximate_answer_of_an_earlier_call_is_not_noted_again() {
    use gx_state::mutant::monitor as sw;
    let (mut w, _, _) = W::new(74, &[]);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &PROG, &mut *w.x);
    env.mana_approx = 5;
    sw::arm(EVERY);
    let o = step::<Full, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut Log, &mut env);
    let seen = sw::take();
    sw::arm(0);
    assert!(matches!(o, Ok(Outcome::Decision(_))), "{o:?}");
    let noted = |b: &sw::Broken| b.id == Id::Approx as u8 && b.count > 0;
    assert!(!seen.iter().any(noted), "{seen:?}");
}
