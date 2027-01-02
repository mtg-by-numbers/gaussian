//! Durations and timestamps: the duration watch ends every 611.2 duration at
//! its point, `CeEnd` frees the record, `CeAdd` stamps from the header
//! counter (613.7b), and simultaneous stamps go in APNAP order with each
//! player's chosen order (613.7m, D15). Nothing allocates.
//! (docs/hld/06-layers.md "Durations", "Timestamps"; CR 514.2, 611.2a,
//! 611.2b, 613.7, 613.7m, 101.4.)

gx_alloc::install!();

use gx_state::event::emit::{RECORD_WORDS, ce_flag, ce_scope, dur, record_to_words};
use gx_state::event::{Event, EventKind, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::ce::stamp::{Pending, apnap_rank, needs_choice, stamp_order};
use gx_view::ce::{self, Point};
use gx_view::chars;
use gx_view::derive::Buffer;
use std::sync::Mutex;

static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);

/// Routine 101 is a layer-2 "gain control of it" to the effect's
/// controller (613.1b); every other routine has no layer part.
struct Prog;

impl Program for Prog {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 101 && i == 0).then_some(Part {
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

type St = n4::Store;
type Dv = n4::Derived;

fn add(g: &mut St, d: &mut Dv, k: u32, src: u32, kind: u8, until: u32, ctl: u8) {
    add_routine(g, d, k, src, 100, kind, until, ctl);
}

/// Adds a record whose `scope` is `obj`, not its source.
fn add_scoped(g: &mut St, d: &mut Dv, k: u32, obj: u32, kind: u8, until: u32) {
    let mut r = CeRecord {
        src: obj,
        scope: obj,
        routine: 100,
        dur_kind: kind,
        until,
        ..CeRecord::ZERO
    };
    r.set_flags(ce_flag::LOCKED);
    let mut p = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut p));
    let ev = Event::new(EventKind::CeAdd, 0).with_c(k);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &p).unwrap();
}

#[allow(clippy::too_many_arguments)]
fn add_routine(
    g: &mut St,
    d: &mut Dv,
    k: u32,
    src: u32,
    routine: u16,
    kind: u8,
    until: u32,
    ctl: u8,
) {
    let mut r = CeRecord {
        src,
        scope: src,
        routine,
        dur_kind: kind,
        until,
        ..CeRecord::ZERO
    };
    r.set_controller(ctl);
    r.set_flags(ce_flag::LOCKED);
    let mut p = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut p));
    let ev = Event::new(EventKind::CeAdd, 0).with_c(k);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &p).unwrap();
}

/// Pulls `chars`, then ends every record the watch names, two at a time:
/// a short `out` is resumable, never silent (F11).
fn end_all(g: &mut St, d: &mut Dv, at: Point) -> usize {
    let mut ended = 0;
    loop {
        let mut w = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
        chars::pull(&*g, d, &Prog, &mut *w).unwrap();
        let mut out = [0u16; 2];
        let r = ce::watch(&*g, &d.view(), at, &|_| false, &mut out);
        for &k in &out[..r.written] {
            let ev = Event::new(EventKind::CeEnd, 0).with_c(k as u32);
            emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
        }
        ended += r.written;
        if r.total == r.written {
            return ended;
        }
    }
}

fn live(g: &St) -> u32 {
    (0..g.ce.len() as u32)
        .filter(|&k| g.ce_free[k as usize / 32] & (1 << (k % 32)) == 0)
        .count() as u32
}

/// 611.2a, 514.2, 514.3a, 800.4m: "until the end of your next turn" goes on through every cleanup step of
/// the turn it was made in and the turns of others, and ends in the cleanup of its controller's next
/// one, or as the turn of a player who left would have begun.
#[test]
fn the_end_of_your_next_turn_is_never_this_turns() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, 0, bf, Cause::Create).with_b(1);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    let a = g.obj(0).unwrap().to_u32();
    let begin = |g: &mut St, d: &mut Dv, seat| {
        emit::<NoJournal, (), St>(g, d, &mut (), &Event::new(EventKind::TurnBegin, 1).with_seat(seat), &[]).unwrap();
    };
    begin(&mut g, &mut d, 2);
    add(&mut g, &mut d, 0, a, dur::END_OF_YOUR_NEXT_TURN, 5, 2);
    for at in [
        Point::Check,
        Point::Cleanup(5),
        Point::Cleanup(5),
        Point::TurnBegins(2),
    ] {
        assert_eq!(end_all(&mut g, &mut d, at), 0, "{at:?}");
    }
    begin(&mut g, &mut d, 3);
    assert_eq!(end_all(&mut g, &mut d, Point::Cleanup(6)), 0);
    begin(&mut g, &mut d, 2);
    assert_eq!(end_all(&mut g, &mut d, Point::Cleanup(9)), 1);
    add(&mut g, &mut d, 0, a, dur::END_OF_YOUR_NEXT_TURN, 9, 2);
    let left = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    g.header.seat_fields[left] = 1 << 2;
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(3)), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(2)), 1);
}

/// 611.2a, 500.7, 613.7b, 800.4m: an effect "during that player's next turn" is made and applies to nothing; the
/// turn of another player neither ends nor wakes it. As that turn begins it is the same effect until end of
/// turn, with its own timestamp; for a player who left it ends then.
#[test]
fn an_effect_of_a_players_next_turn_sleeps_until_it_begins() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, 0, bf, Cause::Create).with_b(1);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    let a = g.obj(0).unwrap().to_u32();
    assert!(dur::asleep(dur::DURING_NEXT_TURN_OF) && !dur::asleep(dur::END_OF_TURN));
    add(&mut g, &mut d, 0, a, dur::DURING_NEXT_TURN_OF, 2, 0);
    for at in [Point::Check, Point::Cleanup(5), Point::TurnBegins(3), Point::TurnBegins(2)] {
        assert_eq!(end_all(&mut g, &mut d, at), 0, "{at:?}");
    }
    assert_eq!(ce::wakes(&*g, 3, 0), None);
    let made = g.ce[0];
    let (k, now) = ce::wakes(&*g, 2, 0).expect("its turn");
    assert_eq!((k, now.dur_kind, now.ts, now.src, now.scope), (0, dur::END_OF_TURN, made.ts, made.src, made.scope));
    assert_eq!(ce::wakes(&*g, 2, 1), None);
    let left = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    g.header.seat_fields[left] = 1 << 2;
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(3)), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(2)), 1);
}

/// 611.2a, 511.3, 800.4m: "until that player's next combat phase ends" goes on through the combat phase it was
/// made in, the ends of turns and the combats of others, and ends with the next one of that player, in the
/// same turn or a later one, or as a turn of theirs would have begun once they have left.
#[test]
fn the_next_combat_of_a_player_is_never_the_one_that_goes_on() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, 0, bf, Cause::Create).with_b(1);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    let a = g.obj(0).unwrap().to_u32();
    let phase = |seat, k, turn| Point::EndOfCombat(dur::combat_phase(seat, k, turn));
    // The creature is seat 0's: its phases count, whoever was active as the record was made.
    let made = dur::combat_phase(0, 1, 5);
    for next in [phase(0, 2, 5), phase(0, 1, 9)] {
        add(&mut g, &mut d, 0, a, dur::END_OF_COMBAT_OF, made, 0);
        for at in [
            Point::Check,
            phase(0, 1, 5),
            Point::Cleanup(5),
            phase(3, 1, 6),
            phase(2, 1, 7),
            Point::TurnBegins(0),
        ] {
            assert_eq!(end_all(&mut g, &mut d, at), 0, "{at:?}");
        }
        assert_eq!(end_all(&mut g, &mut d, next), 1);
    }
    // CR 109.4: a phase of its controller, made in no combat phase.
    add(&mut g, &mut d, 0, a, dur::END_OF_COMBAT_OF, dur::OF_ITS_CONTROLLER, 0);
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(1)), 0);
    assert_eq!(end_all(&mut g, &mut d, phase(1, 1, 6)), 0);
    assert_eq!(end_all(&mut g, &mut d, phase(0, 1, 9)), 1);
}

/// 611.2a, 611.2b, 514.2: each duration ends at its own point and no other;
/// "for as long as you control" ends when a layer-2 effect takes control
/// (D12: the watch reads `chars`' controller, F4).
#[test]
fn every_duration_ends_through_the_watch() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..2 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let a = g.obj(0).unwrap().to_u32();
    let b = g.obj(1).unwrap().to_u32();
    let armed = gx_alloc::check::arm();
    add(&mut g, &mut d, 0, a, dur::END_OF_TURN, 0, 0);
    add(&mut g, &mut d, 1, a, dur::UNTIL_STEP, 7, 0);
    add(&mut g, &mut d, 2, a, dur::WHILE_ON_BATTLEFIELD, b, 0);
    add(&mut g, &mut d, 3, a, dur::UNTIL_YOUR_NEXT_TURN, 0, 2);
    add(&mut g, &mut d, 4, a, dur::INDEFINITE, 0, 0);
    add(&mut g, &mut d, 5, a, dur::WHILE_CONTROLLED, a, 0);
    assert_eq!(live(&g), 6);
    assert_eq!(
        end_all(&mut g, &mut d, Point::Check),
        0,
        "conditions still hold"
    );
    assert_eq!(end_all(&mut g, &mut d, Point::StepBegins(6)), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::StepBegins(7)), 1);
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(1)), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(2)), 1);
    let ev = Event::zone_move(
        0,
        b,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert_eq!(
        end_all(&mut g, &mut d, Point::Check),
        1,
        "its object left the battlefield"
    );
    assert_eq!(end_all(&mut g, &mut d, Point::Cleanup(0)), 1);
    assert_eq!(live(&g), 2, "indefinite and still controlled");
    // Seat 1 gains control of `a` by a layer-2 effect: the store's
    // controller is unchanged, the layer-2 one is not.
    add_routine(&mut g, &mut d, 6, a, 101, dur::INDEFINITE, 0, 1);
    assert_eq!(g.slots[0].controller(), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::Check), 1, "control changed");
    assert_ne!(g.ce_free[0] & 1 << 5, 0, "record 5 ended");
    assert_eq!(live(&g), 2, "indefinite, and the control effect");
    // More records end at once than `out` holds: all of them end.
    for k in 7..12 {
        add(&mut g, &mut d, k, a, dur::END_OF_TURN, 0, 0);
    }
    assert_eq!(end_all(&mut g, &mut d, Point::Cleanup(0)), 5);
    assert_eq!(live(&g), 2);
    assert_eq!(armed.disarm(), 0);
}

/// 613.7b: a `CeAdd` takes the next stamp; later effects have later stamps.
/// A `CeAdd` into a used row, or a `CeEnd` of a free one, is refused and
/// changes nothing.
#[test]
fn ce_add_stamps_and_refuses_bad_rows() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    let t0 = g.header.next_ts;
    add(&mut g, &mut d, 3, 0, dur::INDEFINITE, 0, 0);
    add(&mut g, &mut d, 1, 0, dur::INDEFINITE, 0, 0);
    assert_eq!(g.ce[3].ts, t0);
    assert_eq!(g.ce[1].ts, t0 + 1);
    let before = (g.ce, g.ce_free, g.header.next_ts);
    let p = [0u16; RECORD_WORDS];
    let used = Event::new(EventKind::CeAdd, 0).with_c(3);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &used, &p).is_err());
    let free = Event::new(EventKind::CeEnd, 0).with_c(0);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &free, &[]).is_err());
    let short = Event::new(EventKind::CeAdd, 0).with_c(0);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &short, &p[..3]).is_err());
    assert_eq!((g.ce, g.ce_free, g.header.next_ts), before);
    assert_eq!(armed.disarm(), 0);
}

/// 613.7m, 101.4: simultaneous stamps go in APNAP order from the active
/// seat, then each player's chosen order; a choice is needed only when two
/// of one player's objects have parts in one layer.
#[test]
fn simultaneous_stamps_are_apnap_then_chosen() {
    assert_eq!([0, 1, 2, 3].map(|s| apnap_rank(2, 4, s)), [2, 3, 0, 1]);
    let mut items = [
        Pending {
            seat: 1,
            slot: 9,
            chosen: 0,
        },
        Pending {
            seat: 2,
            slot: 4,
            chosen: 1,
        },
        Pending {
            seat: 2,
            slot: 5,
            chosen: 0,
        },
        Pending {
            seat: 0,
            slot: 1,
            chosen: 0,
        },
    ];
    stamp_order(2, 4, &mut items);
    assert_eq!(items.map(|p| p.slot), [5, 4, 1, 9]);
    let layers = [1 << 10, 1 << 10, 1 << 3, 0];
    assert!(needs_choice(&items, &layers, 2));
    assert!(!needs_choice(&items, &layers, 0));
}

/// CR 400.7, 611.2a, 611.2c, 702.26d: an `INDEFINITE` record scoped to one
/// object survives phasing out and non-battlefield zones (such as exile), and
/// ends at `Point::Check` once that object changes zones (new incarnation);
/// unscoped (`scope = 0`) and locked-set `INDEFINITE` records never end.
#[test]
fn indefinite_scoped_record_ends_when_object_leaves_zone() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..2 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let ex = pack_dest(zone::exile(n4::N), Pos::Top);
    let ev = Event::zone_move(0, 2, ex, Cause::Create).with_b(1);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();

    let a = g.obj(0).unwrap().to_u32();
    let b = g.obj(1).unwrap().to_u32();
    let c = g.obj(2).unwrap().to_u32();
    let armed = gx_alloc::check::arm();

    // Record 0: INDEFINITE scoped to battlefield object `b`.
    add_scoped(&mut g, &mut d, 0, b, dur::INDEFINITE, 0);
    // Record 1: INDEFINITE with `scope = 0` (unscoped).
    add(&mut g, &mut d, 1, 0, dur::INDEFINITE, 0, 0);
    // Record 2: INDEFINITE scoped to exiled object `c` (non-battlefield zone).
    add(&mut g, &mut d, 2, c, dur::INDEFINITE, 0, 0);
    // Record 3: INDEFINITE with a locked-set scope (CR 611.2c).
    {
        let mut r = CeRecord {
            src: a,
            scope: ce_scope::SET,
            routine: 100,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS + n4::S / 16];
        assert!(record_to_words(&r, &mut p[..RECORD_WORDS]));
        let ev = Event::new(EventKind::CeAdd, 0).with_c(3);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &p).unwrap();
    }
    assert_eq!(live(&g), 4);
    assert_eq!(
        end_all(&mut g, &mut d, Point::Check),
        0,
        "all scoped objects still exist in their zones"
    );

    // Phasing `b` out keeps its incarnation (CR 702.26d): nothing ends.
    let phase = Event::new(EventKind::PhaseOut, 0).with_a(b);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &phase, &[]).unwrap();
    assert_eq!(
        end_all(&mut g, &mut d, Point::Check),
        0,
        "phased-out object keeps its incarnation"
    );
    assert_eq!(live(&g), 4);

    // Moving `b` to a graveyard gives it a new incarnation (CR 400.7): only record 0 ends.
    let mv = Event::zone_move(
        0,
        b,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mv, &[]).unwrap();
    assert_eq!(
        end_all(&mut g, &mut d, Point::Check),
        1,
        "scoped indefinite record ends when its object leaves its zone"
    );
    assert_ne!(g.ce_free[0] & 1 << 0, 0, "record 0 ended");
    assert_eq!(g.ce_free[0] & 1 << 1, 0, "scope = 0 record never ends");
    assert_eq!(g.ce_free[0] & 1 << 2, 0, "exiled object record still live");
    assert_eq!(g.ce_free[0] & 1 << 3, 0, "locked-set record never ends");
    assert_eq!(live(&g), 3);
    assert_eq!(end_all(&mut g, &mut d, Point::Check), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::Cleanup(0)), 0);
    assert_eq!(live(&g), 3);
    assert_eq!(armed.disarm(), 0);
}

/// The indices `watch` writes at `at` over view `v`.
fn ends(g: &St, d: &Dv, at: Point) -> ([u16; 16], usize) {
    let mut out = [0u16; 16];
    let w = ce::watch(g, &d.view(), at, &|_| false, &mut out);
    assert_eq!(w.written, w.total);
    (out, w.written)
}

/// #392 (CR 611.2b, D12): only "for as long as you control" reads `chars`.
/// For every other duration kind the watch answers the same over a view
/// never pulled as over a current one, at every point, before and after
/// the records' objects leave; `reads_chars` holds exactly while a live
/// record is `WHILE_CONTROLLED`.
#[test]
fn only_a_controlled_record_reads_chars() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let stale = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..3 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let a = g.obj(0).unwrap().to_u32();
    let b = g.obj(1).unwrap().to_u32();
    let c = g.obj(2).unwrap().to_u32();
    assert!(!ce::reads_chars(&*g), "no record");
    let kinds = [
        dur::INDEFINITE,
        dur::END_OF_TURN,
        dur::UNTIL_STEP,
        dur::WHILE_ON_BATTLEFIELD,
        dur::UNTIL_YOUR_NEXT_TURN,
        dur::END_OF_COMBAT,
        dur::WHILE_TAPPED,
    ];
    for (k, &kind) in kinds.iter().enumerate() {
        let until = if kind == dur::UNTIL_STEP { 7 } else { b };
        add(&mut g, &mut d, k as u32, a, kind, until, (k % 4) as u8);
        add_routine(&mut g, &mut d, 8 + k as u32, c, 100, kind, until, 1);
    }
    assert!(!ce::reads_chars(&*g), "no record reads chars");
    let points = [
        Point::Cleanup(0),
        Point::StepBegins(6),
        Point::StepBegins(7),
        Point::TurnBegins(0),
        Point::TurnBegins(1),
        Point::TurnBegins(3),
        Point::Check,
        Point::EndOfCombat(0),
    ];
    let mut w = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    for leave in [None, Some(b), Some(c)] {
        if let Some(o) = leave {
            let to = pack_dest(zone::graveyard(0), Pos::Top);
            let ev = Event::zone_move(0, o, to, Cause::Destroy);
            emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        }
        chars::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
        for at in points {
            assert_eq!(ends(&g, &stale, at), ends(&g, &d, at), "{at:?} {leave:?}");
        }
    }
    // A "for as long as you control" record, and seat 1 takes `a` by a
    // layer-2 effect: only a current `chars` shows the new controller.
    add(&mut g, &mut d, 20, a, dur::WHILE_CONTROLLED, a, 0);
    assert!(ce::reads_chars(&*g), "a live controlled record");
    add_routine(&mut g, &mut d, 21, a, 101, dur::INDEFINITE, 0, 1);
    chars::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    let (fresh, n) = ends(&g, &d, Point::Check);
    assert!(fresh[..n].contains(&20), "control changed: it ends");
    let (old, n) = ends(&g, &stale, Point::Check);
    assert!(!old[..n].contains(&20), "a stale view misses the change");
    let ev = Event::new(EventKind::CeEnd, 0).with_c(20);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert!(!ce::reads_chars(&*g), "the ended record no longer counts");
}

/// CR 611.2b, 400.7: `dur::WHILE_TAPPED` holds while `until` stays tapped on
/// the battlefield and ends as soon as it untaps or leaves.
#[test]
fn while_tapped_ends_on_untap_or_leave() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..3 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let a = g.obj(0).unwrap().to_u32();
    let b = g.obj(1).unwrap().to_u32();
    let c = g.obj(2).unwrap().to_u32();
    // Tap both `b` and `c` before adding the watched records.
    for o in [b, c] {
        let tap = Event::new(EventKind::Tap, 0).with_a(o);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &tap, &[]).unwrap();
    }
    add(&mut g, &mut d, 1, a, dur::WHILE_TAPPED, b, 0);
    add(&mut g, &mut d, 2, a, dur::WHILE_TAPPED, c, 0);
    assert!(!ce::reads_chars(&*g));
    let (_, n) = ends(&g, &d, Point::Check);
    assert_eq!(n, 0, "both tapped on battlefield: neither ends");
    // Untapping `b` ends record 1; record 2 holds.
    let untap = Event::new(EventKind::Untap, 0).with_a(b);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &untap, &[]).unwrap();
    let (out, n) = ends(&g, &d, Point::Check);
    assert_eq!(&out[..n], &[1]);
    // Destroying `c` ends record 2 as well.
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    let bye = Event::zone_move(0, c, gy, Cause::Destroy);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &bye, &[]).unwrap();
    let (out, n) = ends(&g, &d, Point::Check);
    assert_eq!(&out[..n], &[1, 2]);
}

/// CR 611.2b: `dur::WHILE_CONTROLLED_AND_TAPPED` holds while seat 0 controls `until` and that is tapped,
/// ends as it untaps, and reads `chars` for the controller.
#[test]
fn while_controlled_and_tapped_ends_with_either() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..3 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let [a, b, c] = [0, 1, 2].map(|s| g.obj(s).unwrap().to_u32());
    for o in [b, c] {
        let tap = Event::new(EventKind::Tap, 0).with_a(o);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &tap, &[]).unwrap();
    }
    add(&mut g, &mut d, 1, a, dur::WHILE_CONTROLLED_AND_TAPPED, b, 0);
    add(&mut g, &mut d, 2, a, dur::WHILE_CONTROLLED_AND_TAPPED, c, 1);
    assert!(ce::reads_chars(&*g));
    chars::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    let (out, n) = ends(&g, &d, Point::Check);
    assert_eq!(&out[..n], &[2], "both tapped, but seat 1 does not control `c`");
    let untap = Event::new(EventKind::Untap, 0).with_a(b);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &untap, &[]).unwrap();
    chars::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    let (out, n) = ends(&g, &d, Point::Check);
    assert_eq!(&out[..n], &[1, 2]);
}

/// CR 611.2b, 122.1, 400.7: `dur::WHILE_COUNTER` holds while its one scoped
/// object is on the battlefield with a counter of kind `until`, and ends the
/// moment the last one is removed or the object leaves.
#[test]
fn while_counter_ends_with_the_last_counter_or_on_leaving() {
    const PAGE: u32 = 6;
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..3 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let a = g.obj(0).unwrap().to_u32();
    let b = g.obj(1).unwrap().to_u32();
    let c = g.obj(2).unwrap().to_u32();
    let put = |g: &mut St, d: &mut Dv, k: EventKind, o: u32, n: u32| {
        let ev = Event::new(k, 0).with_seat(SEAT_NONE).with_a(o).with_c(PAGE | n << 8);
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
    };
    put(&mut g, &mut d, EventKind::AddCounters, b, 2);
    put(&mut g, &mut d, EventKind::AddCounters, c, 1);
    // Records 1 and 2 watch `b` and `c`; record 3 watches `a`, with no counter.
    for (k, o) in [(1, b), (2, c), (3, a)] {
        add_scoped(&mut g, &mut d, k, o, dur::WHILE_COUNTER, PAGE);
    }
    assert!(!ce::reads_chars(&*g));
    let (out, n) = ends(&g, &d, Point::Check);
    assert_eq!(&out[..n], &[3], "no counter: it ends at the first check");
    // One of two counters off `b` keeps record 1; the last one ends it.
    put(&mut g, &mut d, EventKind::RemoveCounters, b, 1);
    assert_eq!(ends(&g, &d, Point::Check).1, 1, "one of two left: only record 3");
    put(&mut g, &mut d, EventKind::RemoveCounters, b, 1);
    let (out, n) = ends(&g, &d, Point::Check);
    assert_eq!(&out[..n], &[1, 3]);
    // `c` leaving ends record 2 though no one removed its counter.
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    let bye = Event::zone_move(0, c, gy, Cause::Destroy);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &bye, &[]).unwrap();
    let (out, n) = ends(&g, &d, Point::Check);
    assert_eq!(&out[..n], &[1, 2, 3]);
}

/// CR 702.26d, 702.26f, 611.2b: a "for as long as" record ends as the permanent it tracks
/// phases out, for each of the four kinds. The permanent it affects is another matter: only
/// `dur::WHILE_COUNTER` tracks that one. `dur::WHILE_ON_BATTLEFIELD`, an indefinite record, and what
/// the caller says outlasts phasing go on.
#[test]
fn a_tracked_permanent_that_phases_out_ends_the_record() {
    const PAGE: u32 = 6;
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..2 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let source = g.obj(0).unwrap().to_u32();
    let taken = g.obj(1).unwrap().to_u32();
    let put = |g: &mut St, d: &mut Dv, k: EventKind, o: u32, c: u32| {
        let ev = Event::new(k, 0).with_seat(SEAT_NONE).with_a(o).with_c(c);
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
    };
    put(&mut g, &mut d, EventKind::Tap, source, 0);
    put(&mut g, &mut d, EventKind::AddCounters, taken, PAGE | 1 << 8);
    // Each affects `taken`; all but the counter one track `source`.
    for (k, kind) in [
        (0, dur::WHILE_PHASED_IN),
        (1, dur::WHILE_CONTROLLED),
        (2, dur::WHILE_TAPPED),
        (4, dur::WHILE_ON_BATTLEFIELD),
        (5, dur::INDEFINITE),
    ] {
        add_scoped(&mut g, &mut d, k, taken, kind, source);
    }
    add_scoped(&mut g, &mut d, 3, taken, dur::WHILE_COUNTER, PAGE);
    let check = |g: &St, d: &mut Dv, outlasts: bool| {
        let mut w = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
        chars::pull(g, d, &Prog, &mut *w).unwrap();
        let mut out = [0u16; 16];
        let r = ce::watch(g, &d.view(), Point::Check, &|_| outlasts, &mut out);
        out[..r.written].to_vec()
    };
    assert!(check(&g, &mut d, false).is_empty(), "both are phased in");
    put(&mut g, &mut d, EventKind::PhaseOut, taken, 0);
    assert_eq!(check(&g, &mut d, false), [3], "only the counter one tracks it");
    put(&mut g, &mut d, EventKind::PhaseOut, source, 0);
    assert_eq!(check(&g, &mut d, false), [0, 1, 2, 3], "both are out");
    assert!(check(&g, &mut d, true).is_empty(), "designations go on");
    put(&mut g, &mut d, EventKind::PhaseIn, taken, 0);
    assert_eq!(check(&g, &mut d, false), [0, 1, 2], "only the source is out");
}

/// CR 611.2b: at `Point::Lapse` only a "for as long as" record ends, and `lapse_reads` holds while one is live.
#[test]
fn a_batch_ends_only_what_lasts_for_as_long_as() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..2 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let (a, b) = (g.obj(0).unwrap().to_u32(), g.obj(1).unwrap().to_u32());
    add_scoped(&mut g, &mut d, 0, b, dur::INDEFINITE, 0);
    add(&mut g, &mut d, 1, b, dur::END_OF_TURN, 0, 0);
    assert_eq!(ce::lapse_reads(&*g), None, "no such record");
    add(&mut g, &mut d, 2, a, dur::WHILE_ON_BATTLEFIELD, b, 0);
    assert_eq!(ce::lapse_reads(&*g), Some(false));
    add(&mut g, &mut d, 3, a, dur::WHILE_CONTROLLED, b, 0);
    assert_eq!(ce::lapse_reads(&*g), Some(true));
    assert_eq!(end_all(&mut g, &mut d, Point::Lapse), 0, "both conditions hold");
    let to = pack_dest(zone::graveyard(0), Pos::Top);
    let ev = Event::zone_move(0, b, to, Cause::Destroy);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert_eq!(end_all(&mut g, &mut d, Point::Lapse), 2);
    assert_eq!(end_all(&mut g, &mut d, Point::Check), 1, "what lost its one object waits for the check");
    assert_eq!(live(&g), 1);
}
