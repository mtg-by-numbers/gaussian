//! One replay test per folded event kind the real game never logs (#438;
//! 03 "Invariants and verify", 12 "Replication"). `replay_game.rs` replays a
//! real four-seat game at every decision, but its `NEVER_LOGGED` kinds never
//! reach a replay there; each is replayed here from a minimal batch.
//!
//! Each row is emitted under the `Full` journal with a `Record` as the log
//! (the seam `replay_branches.rs` uses), so the replay rebuilds the live
//! store from the record alone: `verify` must hold. Each test then feeds a
//! second record of the same start the same rows with one operand of the
//! kind's row changed: its replay is a legal fold that leaves a different
//! store, so `verify` against the live store is `ReplayError::Store` (the
//! store compare sees that operand). Every row kind here writes a store
//! field, so the tamper check applies to each.
//!
//! The exactness test at the end walks every folded, non-deferred kind and
//! fails on any kind that has no replay test: here (`COVERED_HERE`, this
//! file and its child `replay_kinds/control.rs`) or in another test
//! (`COVERED_ELSEWHERE`, with a pointer).

gx_alloc::install!();

#[path = "replay_kinds/control.rs"]
mod control;

use gx_log::replay::{Record, ReplayError, verify};
use gx_state::event::emit::library_order::order_head;
use gx_state::event::emit::{face_change, mana};
use gx_state::event::{Event, EventKind as K, FOLDED, counter, designation, emit, next_batch};
use gx_state::journal::Full;
use gx_state::store::n4;
use gx_state::zone::{self, Pos};

type St = n4::Store;
type Rec = Record<St>;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Runs `f` on a thread with room for several four-seat stores by value.
fn big(f: fn()) {
    let _s = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// Slot of the first battlefield permanent; four follow it, owners 0 to 3.
const BF: u16 = 20;

/// Four seats; twenty cards in seat 0's library (slots 0 to 19); four
/// permanents on the battlefield (slots 20 to 23, owned by seats 0 to 3).
/// Built by store writes, so the record starts after them.
fn start() -> St {
    let mut st = St::EMPTY;
    st.header.seat_fields[0] = 4;
    for i in 0..20u16 {
        st.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .expect("create");
    }
    for s in 0..4u16 {
        let bf = zone::battlefield(4);
        st.create(BF + s, 2000 + s, 0, s as u8, bf, Pos::Bottom)
            .expect("create");
    }
    st
}

/// The live store, its record and the rows emitted into it.
struct Bench {
    live: Box<St>,
    d: Box<n4::Derived>,
    rec: Box<Rec>,
    rows: Vec<(Event, Vec<u16>)>,
    /// Store writes on top of `start()` before the record starts.
    prep: fn(&mut St),
    /// The object the last row made (`ObjRef::NONE` for most kinds).
    made: u32,
}

impl Bench {
    fn new() -> Self {
        Self::with(|_| {})
    }

    /// A bench whose start is `start()` with `prep` written on top.
    fn with(prep: fn(&mut St)) -> Self {
        let mut live = Box::new(start());
        prep(&mut live);
        let rec = Box::new(Record::new(*live));
        Self {
            live,
            d: Box::new(n4::Derived::ZERO),
            rec,
            rows: Vec::new(),
            prep,
            made: 0,
        }
    }

    /// The live object in `slot`.
    fn obj(&self, slot: u16) -> u32 {
        self.live.obj(slot).expect("obj").to_u32()
    }

    /// Emits `make(batch)` under `Full` into the record, with `payload`, as
    /// a batch of one.
    fn emit(&mut self, make: impl FnOnce(u16) -> Event, payload: &[u16]) -> Event {
        let batch = next_batch(&mut *self.live).expect("batch");
        let ev = make(batch);
        let made = emit::<Full, Rec, St>(&mut self.live, &mut self.d, &mut self.rec, &ev, payload)
            .expect("emit");
        self.made = made.to_u32();
        self.rows.push((ev, payload.to_vec()));
        ev
    }

    /// The record replays to the live store; returns the rows replayed.
    fn replays(&self) -> u32 {
        match verify(&self.rec, &self.live) {
            Ok(r) => r.events,
            Err(e) => panic!("the record does not replay: {e:?}"),
        }
    }

    /// A record of the same start fed the same rows with the last one replaced by
    /// `ev` (payload `p`), verified against the live store.
    fn tampered(&self, ev: Event, p: &[u16]) -> Option<ReplayError> {
        let mut base = start();
        (self.prep)(&mut base);
        let mut rec = Box::new(Record::new(base));
        let last = self.rows.len() - 1;
        for (i, (row, words)) in self.rows.iter().enumerate() {
            let (row, words) = if i == last {
                (&ev, p)
            } else {
                (row, words.as_slice())
            };
            rec.record_with(row, words).expect("record");
        }
        verify(&rec, &self.live).err()
    }

    /// Replays, then checks that `ev` in place of the last row is refused
    /// with `Store`: `what` names the operand changed.
    fn check(&self, rows: u32, ev: Event, p: &[u16], what: &str) {
        assert_eq!(self.replays(), rows);
        assert_eq!(
            self.tampered(ev, p),
            Some(ReplayError::Store),
            "a replay with another {what} must not match"
        );
    }
}

/// `LibraryOrder` (CR 701.22a, 701.25a): the staged order at `c` goes to
/// the record's body words; another order leaves another library.
#[test]
fn a_library_order_replays() {
    big(|| {
        let mut b = Bench::new();
        let words = [order_head(3, false), 5, 2, 9];
        let ev = b.emit(|id| Event::new(K::LibraryOrder, id).with_seat(0), &words);
        // Past the version word and the entry's header (#439).
        assert_eq!(
            &b.rec.bodies()[3..],
            &words[..],
            "the record holds the order"
        );
        b.check(1, ev, &[order_head(3, false), 2, 5, 9], "order");
    });
}

/// `LibraryRandomBottom` (CR 401.4, 401.5, 400.7): rotates listed cards to
/// the bottom, clears `known` and `status::REVEALED`, advances `incarnation`,
/// and replays to the exact store.
#[test]
fn library_random_bottom_replays() {
    use gx_state::zone::status;
    big(|| {
        let mut b = Bench::with(|st| {
            st.slots[5].known = 0b1111;
            st.slots[5].status |= status::REVEALED;
        });
        let inc5 = b.live.slots[5].incarnation;
        let inc2 = b.live.slots[2].incarnation;
        let words = [2u16, 5, 2];
        let ev = b.emit(
            |id| Event::new(K::LibraryRandomBottom, id).with_seat(0),
            &words,
        );
        // Past the version word and the entry's header (#439).
        assert_eq!(
            &b.rec.bodies()[3..],
            &words[..],
            "the record holds the order"
        );
        assert_eq!(b.live.slots[5].known, 0);
        assert_eq!(b.live.slots[5].status & status::REVEALED, 0);
        assert_eq!(b.live.slots[5].incarnation, zone::next_incarnation(inc5));
        assert_eq!(b.live.slots[2].incarnation, zone::next_incarnation(inc2));
        let lib = b.live.zone_slots(zone::library(0));
        assert_eq!(&lib[lib.len() - 2..], &[5, 2]);
        b.check(1, ev, &[2, 2, 5], "order");
    });
}

/// `Reveal` (CR 701.20) and `LookAt` OR a seat mask into the `known` byte
/// of a library card (known to no seat before); `Conceal` (CR 406.3) takes a
/// seat out of it.
#[test]
fn reveal_look_at_and_conceal_replay() {
    big(|| {
        let mut b = Bench::new();
        let (o, o2) = (b.obj(0), b.obj(1));
        let ev = b.emit(|id| Event::new(K::Reveal, id).with_a(o).with_b(0b0010), &[]);
        b.check(1, ev.with_b(0b0100), &[], "seat mask");
        let ev = b.emit(|id| Event::new(K::LookAt, id).with_a(o).with_b(0b1000), &[]);
        b.check(2, ev.with_a(o2), &[], "object");
        let known = |b: &Bench| b.live.slots.iter().find(|s| s.known != 0).map(|s| s.known);
        assert_eq!(known(&b), Some(0b1010));
        let ev = b.emit(|id| Event::new(K::Conceal, id).with_a(o).with_b(0b0010), &[]);
        assert_eq!(known(&b), Some(0b1000));
        b.check(3, ev.with_b(0b1000), &[], "seat mask");
    });
}

/// `PhaseOut` and `PhaseIn` (CR 702.26) set and clear the phased-out bit.
#[test]
fn phasing_replays() {
    big(|| {
        let mut b = Bench::new();
        let (o, o2) = (b.obj(BF), b.obj(BF + 1));
        let ev = b.emit(|id| Event::new(K::PhaseOut, id).with_a(o), &[]);
        b.check(1, ev.with_a(o2), &[], "object");
        let ev = b.emit(|id| Event::new(K::PhaseIn, id).with_a(o), &[]);
        b.check(2, ev.with_a(o2), &[], "object");
    });
}

/// `TurnFaceDown` (CR 701.40, 708.2), `TurnFaceUp` (CR 708.8) and `SetFace`
/// (CR 701.27, 712.15): the face byte, the face-down profile and the status.
#[test]
fn face_changes_replay() {
    big(|| {
        let mut b = Bench::new();
        let (o, o2) = (b.obj(BF), b.obj(BF + 1));
        let ev = b.emit(|id| Event::new(K::TurnFaceDown, id).with_a(o), &[]);
        b.check(1, ev.with_cause(1), &[], "face-down profile");
        let ev = b.emit(|id| Event::new(K::TurnFaceUp, id).with_a(o), &[]);
        b.check(2, ev.with_a(o2), &[], "object");
        let ev = b.emit(
            |id| {
                Event::new(K::SetFace, id)
                    .with_a(o)
                    .with_cause(face_change::TRANSFORM)
                    .with_c(1)
            },
            &[],
        );
        b.check(3, ev.with_c(2), &[], "face index");
    });
}

/// `Attach` (CR 701.3a), `Unattach` (CR 701.3d) and `ControlChange` (CR
/// 613.1b, 701.12): the attach chain and the controller.
#[test]
fn attachment_and_control_replay() {
    big(|| {
        let mut b = Bench::new();
        let (o, host, other) = (b.obj(BF), b.obj(BF + 1), b.obj(BF + 2));
        let ev = b.emit(|id| Event::new(K::Attach, id).with_a(o).with_b(host), &[]);
        b.check(1, ev.with_b(other), &[], "host");
        let ev = b.emit(|id| Event::new(K::Unattach, id).with_a(o), &[]);
        b.check(2, ev.with_a(other), &[], "object");
        let ev = b.emit(
            |id| Event::new(K::ControlChange, id).with_a(o).with_seat(1),
            &[],
        );
        b.check(3, ev.with_seat(2), &[], "controller");
    });
}

/// `Designate` and `Undesignate` (CR 726, 727): a seat designation bit.
#[test]
fn designations_replay() {
    big(|| {
        let mut b = Bench::new();
        let monarch = u32::from(designation::MONARCH);
        let ev = b.emit(
            |id| Event::new(K::Designate, id).with_seat(1).with_c(monarch),
            &[],
        );
        b.check(1, ev.with_seat(2), &[], "seat");
        let ev = b.emit(
            |id| Event::new(K::Undesignate, id).with_seat(1).with_c(monarch),
            &[],
        );
        let other = u32::from(designation::INITIATIVE);
        b.check(2, ev.with_c(other), &[], "designation");
    });
}

/// `AddCounters` and `RemoveCounters` (CR 122.1, 122.6) on an object and on
/// a seat (poison, CR 122.1f).
#[test]
fn counters_replay() {
    big(|| {
        let mut b = Bench::new();
        let o = b.obj(BF);
        let n = |id: u8, n: u32| u32::from(id) | n << 8;
        let ev = b.emit(
            |id| Event::new(K::AddCounters, id).with_a(o).with_c(n(3, 2)),
            &[],
        );
        b.check(1, ev.with_c(n(3, 3)), &[], "count");
        let ev = b.emit(
            |id| Event::new(K::RemoveCounters, id).with_a(o).with_c(n(3, 1)),
            &[],
        );
        b.check(2, ev.with_c(n(3, 2)), &[], "count");
        let poison = counter::POISON;
        let ev = b.emit(
            |id| {
                Event::new(K::AddCounters, id)
                    .with_seat(1)
                    .with_c(n(poison, 2))
            },
            &[],
        );
        b.check(3, ev.with_seat(2), &[], "seat");
        let ev = b.emit(
            |id| {
                Event::new(K::RemoveCounters, id)
                    .with_seat(1)
                    .with_c(n(poison, 1))
            },
            &[],
        );
        b.check(4, ev.with_c(n(poison, 2)), &[], "count");
    });
}

/// `MarkDamage` (CR 120.3) and `ClearDamage` (CR 514.2): marked damage.
#[test]
fn damage_replays() {
    big(|| {
        let mut b = Bench::new();
        let (o, src) = (b.obj(BF), b.obj(BF + 1));
        let ev = b.emit(
            |id| {
                Event::new(K::MarkDamage, id)
                    .with_a(o)
                    .with_b(src)
                    .with_c(3)
            },
            &[],
        );
        b.check(1, ev.with_c(4), &[], "amount");
        let ev = b.emit(|id| Event::new(K::ClearDamage, id).with_a(o).with_b(1), &[]);
        b.check(2, ev.with_b(0), &[], "amount (0 clears all)");
    });
}

/// `EmptyPool` (CR 500.4): a seat's pool after an `AddMana`.
#[test]
fn an_emptied_pool_replays() {
    big(|| {
        let mut b = Bench::new();
        let two = mana::word(mana::key(0, 1, mana::GENERIC), 2);
        b.emit(
            |id| Event::new(K::AddMana, id).with_seat(1).with_c(two),
            &[],
        );
        let ev = b.emit(|id| Event::new(K::EmptyPool, id).with_seat(1), &[]);
        b.check(2, ev.with_seat(2), &[], "seat");
    });
}

/// Folded kinds whose replay this file tests, by name.
const COVERED_HERE: &[&str] = &[
    "LibraryOrder",
    "LibraryRandomBottom",
    "Reveal",
    "LookAt",
    "Conceal",
    "PhaseOut",
    "PhaseIn",
    "TurnFaceUp",
    "TurnFaceDown",
    "SetFace",
    "Attach",
    "Unattach",
    "ControlChange",
    "Designate",
    "Undesignate",
    "AddCounters",
    "RemoveCounters",
    "MarkDamage",
    "ClearDamage",
    "EmptyPool",
    // replay_kinds/control.rs
    "PushAbility",
    "CopyStack",
    "PopStack",
    "AddTurn",
    "SkipNext",
    "DropTurn",
    "DeclareBlocker",
    "ReselectAttack",
    "CeAdd",
    "CeEnd",
    "ShieldAdd",
    "ShieldUse",
    "ShieldEnd",
    "DelayedEnd",
    "TriggerPut",
    "PendingLki",
    "TargetLki",
    "GroupLki",
    "SourceLki",
    "LinkSet",
    "LinkClear",
    "Restart",
    "Tally",
    "Act",
    "TailOwed",
    "SbaChecked",
    "DeathtouchSeen",
    "EmptyBatch",
];

/// Folded kinds whose replay another test covers, each with its pointer.
/// The pointer for the kinds the real game logs: `replay_game.rs` replays
/// its record at every decision, and its census (`NEVER_LOGGED`) is exact.
const GAME: &str = "replay_game.rs: logged by the real game, replayed at every decision";

const COVERED_ELSEWHERE: &[(&str, &str)] = &[
    ("ZoneMove", GAME),
    ("Draw", GAME),
    ("Shuffle", GAME),
    ("Tap", GAME),
    ("Untap", GAME),
    ("GainLife", GAME),
    ("LoseLife", GAME),
    ("DamageDealt", GAME),
    ("AddMana", GAME),
    ("SpendMana", GAME),
    ("PushSpell", GAME),
    ("CastCommitted", GAME),
    ("ChoiceMade", GAME),
    ("SetDecision", GAME),
    ("FramePush", GAME),
    ("FramePop", GAME),
    ("FrameSet", GAME),
    ("TurnBegin", GAME),
    ("StepBegin", GAME),
    ("StepEnd", GAME),
    ("PriorityTo", GAME),
    ("AddStep", GAME),
    ("DeclareAttacker", GAME),
    ("RemoveFromCombat", GAME),
    ("Chance", GAME),
    ("SeatLeaves", GAME),
    ("GameOver", GAME),
    ("GameSetup", GAME),
    ("StackWord", GAME),
    ("CombatSnap", GAME),
    (
        "DelayedAdd",
        "replay_branches.rs: a_delayed_trigger_replays",
    ),
    ("TriggerPend", "replay.rs: the wipe's pending triggers"),
];

/// Every folded kind (defined, not deferred) has a replay test, and every
/// listed name is such a kind, listed once.
#[test]
fn every_folded_kind_has_a_replay_test() {
    let listed: Vec<&str> = COVERED_HERE
        .iter()
        .copied()
        .chain(COVERED_ELSEWHERE.iter().map(|(k, _)| *k))
        .collect();
    let folded: Vec<&str> = K::ALL
        .iter()
        .filter(|k| !k.is_deferred() && FOLDED & k.mask() != 0)
        .map(|k| k.name())
        .collect();
    let missing: Vec<&str> = folded
        .iter()
        .copied()
        .filter(|k| !listed.contains(k))
        .collect();
    let stray: Vec<&str> = listed
        .iter()
        .copied()
        .filter(|k| !folded.contains(k))
        .collect();
    let twice: Vec<&str> = listed
        .iter()
        .enumerate()
        .filter(|(i, k)| listed[..*i].contains(k))
        .map(|(_, k)| *k)
        .collect();
    assert!(
        missing.is_empty() && stray.is_empty() && twice.is_empty(),
        "folded kinds with no replay test: {missing:?}; listed names that are no folded kind: {stray:?}; listed twice: {twice:?}"
    );
}
