//! The control door: frame, decision and turn folds, their journal under
//! `Cast` and caller marks, the turn plan, stack abilities, rollback's dirty
//! bits, kept random results, token creation and the seat and incarnation
//! guards (docs/hld/03-events-journal.md, 04-control-stack.md; D2, D6, D11,
//! D20; CR 111.1, 117.4, 400.7, 500.7, 602.2a, 734.1).

gx_alloc::install!();

use gx_state::event::emit::{
    CREATE_TOKEN, DECISION_PENDING, NO_BODY, enter_face, frame, frame_bytes, frame_set,
    set_decision,
};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitDerived, EmitError, Event, EventKind as K, Purpose, SourceFlag, WRITES, emit, facet, keep,
    open_mark, rollback,
};
use gx_state::journal::{Capacity, Journal, NoJournal, Undo};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, MoveError, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(g, d, &mut (), &ev, p)
}

/// Four seats, a 10-card library for seat 0, two permanents.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    let mut d = Box::new(Dv::ZERO);
    for i in 0..12u16 {
        let z = if i < 10 {
            zone::library(0)
        } else {
            zone::battlefield(4)
        };
        // A library holds only its owner's cards (CR 400.3).
        let owner = if i < 10 { 0 } else { (i % 4) as u32 };
        let ev = Event::zone_move(0, i as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + i as u32) | (owner << 24));
        em::<NoJournal>(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

fn push(size: usize, kind: u8, body: u32) -> Event {
    Event::new(K::FramePush, 1)
        .with_a(body)
        .with_c(frame_bytes(kind, size, 0))
}

/// Game, Turn, Step, Priority: 128 bytes, as 04's "a pass".
fn stack(g: &mut St, d: &mut Dv) {
    for (size, kind) in [(80, 1), (16, 2), (16, 3), (16, 4)] {
        em::<NoJournal>(g, d, push(size, kind, NO_BODY), &[]).unwrap();
    }
    assert_eq!(
        (g.control.used, g.control.top, g.control.depth),
        (128, 112, 4)
    );
}

/// The audit's probe: push, set and pop frames under a `Cast` mark, roll
/// back, and the store is byte-equal to the mark (03 "Invariants").
#[test]
fn frames_under_a_cast_mark_roll_back_byte_equal() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    stack(&mut g, &mut d);
    let snap = *g;
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let body = [7u16; 28];
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, push(64, 5, 0), &body).unwrap();
    em::<NoJournal>(&mut g, &mut d, push(24, 6, NO_BODY), &[]).unwrap();
    let set = Event::new(K::FrameSet, 1)
        .with_b(9)
        .with_c(frame_set(128 + 9, 1));
    em::<NoJournal>(&mut g, &mut d, set, &[]).unwrap();
    let (a, b) = set_decision(1, 1, 2, 0, 192, 3);
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::SetDecision, 1).with_a(a).with_b(b),
        &[],
    )
    .unwrap();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::ChoiceMade, 1).with_b(42).with_c(200),
        &[],
    )
    .unwrap();
    em::<NoJournal>(&mut g, &mut d, Event::new(K::FramePop, 1), &[]).unwrap();
    assert_eq!(g.control.used, 192);
    assert_eq!(g.frames[128 + 9], 9);
    assert_eq!(g.frames[192..216], [0u8; 24], "a pop zeroes its bytes");
    assert_eq!(
        g.mark_buffer.head(),
        0,
        "nothing below the marking frame was written"
    );
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "store byte-equal after rollback");
}

/// `Undo` undoes a whole transition in place (03 mode table): a pass writes
/// the counter below `top`, pops `Priority` and `Step`, pushes a new `Step`;
/// a caller mark rolls all of it back, nested marks included.
#[test]
fn a_caller_mark_undoes_a_whole_transition() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    stack(&mut g, &mut d);
    let snap = *g;
    let outer = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    let pass = Event::new(K::FrameSet, 2)
        .with_b(3)
        .with_c(frame_set(112 + 8, 1));
    em::<Undo>(&mut g, &mut d, pass, &[]).unwrap();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::PriorityTo, 2).with_seat(2),
        &[],
    )
    .unwrap();
    em::<Undo>(&mut g, &mut d, Event::new(K::FramePop, 2), &[]).unwrap();
    em::<Undo>(&mut g, &mut d, Event::new(K::FramePop, 2), &[]).unwrap();
    let mid = *g;
    let inner = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em::<Undo>(&mut g, &mut d, push(16, 3, 0), &[5u16; 4]).unwrap();
    em::<Undo>(&mut g, &mut d, Event::new(K::StepBegin, 3).with_c(4), &[]).unwrap();
    em::<Undo>(&mut g, &mut d, push(16, 4, NO_BODY), &[]).unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), inner, &mut [], &[]).unwrap();
    assert!(*g == mid, "inner rollback byte-equal");
    em::<Undo>(&mut g, &mut d, push(48, 7, NO_BODY), &[]).unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), outer, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "outer rollback byte-equal");
}

/// The turn plan's entries (CR 500.8): equal ones that wait are one entry with
/// a number, one use of it becomes an entry of its own, and what is over goes
/// out; a rollback to before each edit gives the plan back byte for byte.
#[test]
fn plan_entries_join_split_and_drop_and_a_rollback_undoes_each() {
    use gx_state::event::plan_entry::{DROP, SPLIT, get, joined};
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let (combat, main) = (0x82u32, 0x83u32);
    let pair = combat | main << 8 | main << 16;
    let row = |c: u32, flags: u8| Event::new(K::AddStep, 1).with_c(c).with_flags(flags);
    let edits = [
        row(pair, 0),
        row(pair, 0).with_b(u32::from(joined(1, 2))),
        row(pair, 0).with_b(u32::from(joined(1, 2))),
        row(combat | main << 8, 0).with_b(u32::from(joined(1, 2))),
        row(2 << 8, SPLIT),
        row(0b1100, DROP),
    ];
    let (c, m) = ((0x82, 0x83), (0x83, 0x82));
    let want: [&[((u8, u8), u8)]; 6] = [
        &[(c, 0), (m, 0)],
        &[(c, 1), (m, 1)],
        &[(c, 2), (m, 2)],
        &[(c, 2), (m, 2), (c, 0)],
        &[(c, 1), (m, 1), (c, 0), (m, 0), (c, 0)],
        &[(c, 1), (m, 1), (c, 0)],
    ];
    for (ev, want) in edits.into_iter().zip(want) {
        let before = *g;
        let mark = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        em::<Undo>(&mut g, &mut d, ev, &[]).unwrap();
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).unwrap();
        assert!(*g == before, "undone byte for byte");
        em::<Undo>(&mut g, &mut d, ev, &[]).unwrap();
        let plan = g.turn_plan;
        let got: Vec<_> = (0..plan.n_ins())
            .map(|e| get(&plan.inserted, e))
            .map(|(id, after, more)| ((id, after), more))
            .collect();
        assert_eq!(got, want);
        let used = 2 * got.len();
        assert!(plan.inserted[used..].iter().all(|&b| b == 0), "the rest is zero");
    }
    let full = (0..5).map(|i| row(combat | (0x80 + i) << 8, 0));
    let last = full.map(|ev| em::<Undo>(&mut g, &mut d, ev, &[]).is_ok());
    assert!(last.eq([true; 5]), "eight entries");
    let before = *g;
    assert!(em::<Undo>(&mut g, &mut d, row(combat, 0), &[]).is_err(), "a ninth");
    assert!(em::<Undo>(&mut g, &mut d, row(1 << 8, SPLIT), &[]).is_err(), "a ninth");
    assert!(*g == before, "a refused edit writes nothing");
    for bad in [row(0x10, 0), row(9 | 1 << 8, SPLIT), row(0x100, DROP), row(0, 3)] {
        assert!(em::<Undo>(&mut g, &mut d, bad, &[]).is_err());
    }
}

/// The number of an entry ends at 63 more: the next equal one is an entry of its
/// own, so 512 equal phases can wait, and one more is the plan's named stop.
#[test]
fn a_full_number_begins_a_new_plan_entry_and_a_full_plan_stops_by_name() {
    use gx_state::event::plan_entry::{MORE_MAX, get, joined};
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let ev = |n: u8| {
        let join = n.checked_sub(1).map_or(0, |e| joined(e, n));
        Event::new(K::AddStep, 1).with_c(0x8282).with_b(u32::from(join))
    };
    for n in 1..=512u32 {
        let ev = ev(g.turn_plan.n_ins());
        em::<Undo>(&mut g, &mut d, ev, &[]).unwrap();
        let plan = g.turn_plan;
        let all = (0..plan.n_ins()).map(|e| get(&plan.inserted, e));
        let waiting: u32 = all.map(|(_, _, more)| u32::from(more) + 1).sum();
        assert_eq!(waiting, n);
    }
    assert_eq!((g.turn_plan.n_ins(), get(&g.turn_plan.inserted, 7).2), (8, MORE_MAX));
    let before = *g;
    let stop = em::<Undo>(&mut g, &mut d, ev(8), &[]).unwrap_err();
    assert!(format!("{stop:?}").contains("TurnPlan"), "{stop:?}");
    assert!(*g == before);
}

/// Every new fold writes only its write-set (03 "Invariants and verify").
#[test]
fn control_folds_write_only_their_write_sets() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    stack(&mut g, &mut d);
    let (a, b) = set_decision(0, 0, 1, 0, 112, 2);
    let src = g.obj(10).unwrap().to_u32();
    let rows = [
        push(24, 6, NO_BODY),
        Event::new(K::FrameSet, 1)
            .with_b(1)
            .with_c(frame_set(120, 2)),
        Event::new(K::SetDecision, 1).with_a(a).with_b(b),
        Event::new(K::ChoiceMade, 1).with_b(5).with_c(136),
        Event::new(K::FramePop, 1),
        Event::new(K::PriorityTo, 1).with_seat(1),
        Event::new(K::TurnBegin, 1).with_seat(3),
        Event::new(K::StepBegin, 1).with_c(2),
        Event::new(K::StepEnd, 1).with_c(2),
        Event::new(K::AddTurn, 1).with_seat(2),
        Event::new(K::AddStep, 1).with_c(5 | 4 << 8),
        Event::new(K::SkipNext, 1).with_seat(0).with_c(2),
        Event::new(K::PushAbility, 1)
            .with_seat(1)
            .with_a(300)
            .with_b(src)
            .with_c(2),
    ];
    for ev in rows {
        let before = *g;
        em::<NoJournal>(&mut g, &mut d, ev, &[]).unwrap();
        let k = ev.event_kind().unwrap();
        let t = before.touched(&g);
        assert_eq!(t & !WRITES[k as usize], 0, "{k:?} wrote {t:#x}");
    }
    let ab = g.obj(300).unwrap();
    assert_eq!(g.slots[300].zone, zone::stack(4));
    assert_eq!(
        (g.slots[300].stack_ability, g.slots[300].controller()),
        (2, 1)
    );
    let before = *g;
    let pop = Event::new(K::PopStack, 1)
        .with_a(ab.to_u32())
        .with_cause(Cause::Resolve as u8);
    em::<NoJournal>(&mut g, &mut d, pop, &[]).unwrap();
    let t = before.touched(&g);
    assert_eq!(
        t & !WRITES[K::PopStack as usize],
        0,
        "PopStack wrote {t:#x}"
    );
    assert!(g.obj(300).is_none());
    assert_eq!(g.turn_plan.turn_no, 1);
    assert_eq!(
        (g.turn_plan.active, g.turn_plan.cursor, g.turn_plan.skips),
        (3, 2, [1 << 6, 0, 0, 0, 0, 0, 0, 0])
    );
    assert_eq!((g.header.seat_fields[2], g.header.seat_fields[3]), (3, 3));
}

/// The turn plan: eight queued extra turns, a ninth stalls; an extra turn
/// begins from the queue; rollback restores the plan.
#[test]
fn turn_plan_queues_and_rolls_back() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    for s in 0..8u8 {
        em::<Undo>(
            &mut g,
            &mut d,
            Event::new(K::AddTurn, 1).with_seat(s % 4),
            &[],
        )
        .unwrap();
    }
    match em::<Undo>(&mut g, &mut d, Event::new(K::AddTurn, 1).with_seat(0), &[]) {
        Err(EmitError::Capacity(c)) => assert_eq!(c.what, Capacity::TurnPlan),
        r => panic!("ninth extra turn: {r:?}"),
    }
    assert_eq!(g.turn_plan.n_extra(), 8);
    let extra = Event::new(K::TurnBegin, 1).with_seat(3).with_flags(1);
    em::<Undo>(&mut g, &mut d, extra, &[]).unwrap();
    assert_eq!((g.turn_plan.n_extra(), g.turn_plan.extra_turns[0]), (7, 2));
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap);
}

/// A frame push past `6 x S` bytes is a capacity stall and changes nothing.
#[test]
fn frame_overflow_is_a_capacity_stall() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    stack(&mut g, &mut d);
    let before = *g;
    match em::<NoJournal>(&mut g, &mut d, push(3800, 9, NO_BODY), &[]) {
        Err(EmitError::Capacity(c)) => assert_eq!(c.what, Capacity::Frames),
        r => panic!("{r:?}"),
    }
    assert!(*g == before);
    assert!(
        em::<NoJournal>(
            &mut g,
            &mut d,
            Event::new(K::FrameSet, 1).with_c(frame_set(128, 1)),
            &[]
        )
        .is_err()
    );
}

/// Rollback sets dirty the seats whose header facets it restored, and a
/// view can consume dirty bits and bump its generation.
#[test]
fn rollback_sets_header_seat_dirty_and_views_consume_bits() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::SeatLeaves, 1).with_b(1 << 2),
        &[],
    )
    .unwrap();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::PriorityTo, 1).with_seat(1),
        &[],
    )
    .unwrap();
    let mut dr = d.regions();
    assert_ne!(dr.take_seat(2, facet::SEAT_STATUS), 0);
    dr.clear_all(u64::MAX);
    assert_eq!(dr.dirty_seat(2), 0);
    let v = dr.view_generation(3);
    dr.bump_view(3);
    assert_eq!(dr.view_generation(3), v + 1);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    let dr = d.regions();
    assert_ne!(
        dr.dirty_seat(2) & facet::SEAT_STATUS,
        0,
        "left seat dirty again"
    );
    assert_ne!(
        dr.dirty_seat(1) & facet::CONTROL,
        0,
        "old priority holder dirty"
    );
    assert_eq!(g.header.seat_fields[4], 0);
}

/// A kept `Tape` shuffle keeps its order after the payload is gone.
#[test]
fn a_kept_tape_shuffle_keeps_its_order() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let mut order = [9u16, 8, 7, 6, 5, 4, 3, 2, 1, 0];
    let sh = Event::shuffle(1, 0, 0, SourceFlag::Tape);
    em::<Undo>(&mut g, &mut d, sh, &order).unwrap();
    let after = *g;
    keep(&mut *g, &[sh], &order).unwrap();
    order = [0; 10]; // Scratch reused at a decision (D2).
    let mut keeps = [Event::ZERO; 2];
    let armed = gx_alloc::check::arm();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut keeps, &order).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(g.slots == after.slots && g.order == after.order && g.header.rng == snap.header.rng);
}

/// A kept `Rng` shuffle is not redrawn from the restored generator,
/// even after an un-kept `Chance` before it.
#[test]
fn a_kept_rng_shuffle_is_not_redrawn() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let v = Rng::new(g.rng().unwrap()).chance(Purpose::Coin, 2).unwrap();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::chance(1, Purpose::Coin, 2, v, SourceFlag::Rng),
        &[],
    )
    .unwrap();
    let mut order = [0u16; 10];
    Rng::new(g.rng().unwrap()).shuffle(&mut order).unwrap();
    let sh = Event::shuffle(1, 0, 0, SourceFlag::Rng);
    em::<Undo>(&mut g, &mut d, sh, &order).unwrap();
    let kept: Vec<u16> = g
        .zone_slots(zone::library(0))
        .iter()
        .map(|&s| g.slots[s as usize].card)
        .collect();
    keep(&mut *g, &[sh], &order).unwrap();
    let mut keeps = [Event::ZERO; 2];
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut keeps, &[]).unwrap();
    let now: Vec<u16> = g
        .zone_slots(zone::library(0))
        .iter()
        .map(|&s| g.slots[s as usize].card)
        .collect();
    assert_eq!(now, kept);
    assert_eq!(g.header.rng, snap.header.rng, "generator as at the mark");
    let short = keep(&mut *g, &[sh], &[]);
    assert_eq!(short, Ok(false), "no mark open");
}

/// `Create` makes a token with its `base` (D20, CR 111.1).
#[test]
fn create_makes_a_token() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let ev = Event::zone_move(
        1,
        400 | 77 << 16,
        pack_dest(zone::battlefield(4), Pos::Top),
        Cause::Create,
    )
    .with_b(77 | 2 << 24)
    .with_flags(CREATE_TOKEN);
    em::<NoJournal>(&mut g, &mut d, ev, &[]).unwrap();
    let s = g.slots[400];
    assert_eq!(s.status & (status::TOKEN | status::COPY), status::TOKEN);
    assert_eq!((s.base, s.owner()), (77, 2));
    let o = g.obj(400).unwrap().to_u32();
    let mv = Event::zone_move(
        1,
        o,
        pack_dest(zone::graveyard(2), Pos::Top),
        Cause::Destroy,
    );
    em::<NoJournal>(&mut g, &mut d, mv, &[]).unwrap();
    assert_ne!(
        g.slots[400].status & status::TOKEN,
        0,
        "a token stays a token (CR 111.7)"
    );
    let bad = Event::zone_move(1, o, 0, Cause::Effect).with_flags(CREATE_TOKEN);
    assert!(em::<NoJournal>(&mut g, &mut d, bad, &[]).is_err());
    let live_o = g.obj(400).unwrap().to_u32();
    let bad_tapped = Event::zone_move(
        1,
        live_o,
        pack_dest(zone::battlefield(4), Pos::Top),
        Cause::Effect,
    )
    .with_flags(enter_face::CREATE_TAPPED);
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, bad_tapped, &[]),
        Err(EmitError::BadOperand(K::ZoneMove))
    );
}

/// A draw for a seat at or above N is refused, never a panic.
#[test]
fn a_draw_for_no_seat_is_refused() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    assert_eq!(g.draw(15), Err(MoveError::BadSeat));
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, Event::new(K::Draw, 0), &[]),
        Err(EmitError::BadOperand(K::Draw))
    );
}

/// An incarnation about to wrap is a counted capacity stall (CR 400.7).
#[test]
fn incarnation_wrap_is_a_capacity_stall() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    g.slots[10].incarnation = u16::MAX;
    let o = ObjRef {
        slot: 10,
        incarnation: u16::MAX,
    }
    .to_u32();
    let mv = Event::zone_move(
        1,
        o,
        pack_dest(zone::graveyard(2), Pos::Top),
        Cause::Destroy,
    );
    match em::<NoJournal>(&mut g, &mut d, mv, &[]) {
        Err(EmitError::Capacity(c)) => assert_eq!(c.what, Capacity::Incarnation),
        r => panic!("{r:?}"),
    }
}

/// The mark buffer's measured capacity (03, "Undo marks"): zone moves under
/// one mark and a 99-card shuffle, printed for the docs.
#[test]
fn mark_buffer_capacity_measured() {
    gx_alloc::alone!();
    let _s = serial();
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(7));
    let mut d = Box::new(Dv::ZERO);
    for i in 0..219u16 {
        let z = if i < 99 {
            zone::library(0)
        } else {
            zone::battlefield(4)
        };
        // Library cards are seat 0's own (CR 400.3).
        let owner = if i < 99 { 0 } else { (i % 4) as u32 };
        let ev = Event::zone_move(0, i as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(i as u32 | owner << 24);
        em::<NoJournal>(&mut g, &mut d, ev, &[]).unwrap();
    }
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let mut n = 0;
    for i in 99..219u16 {
        let o = g.obj(i).unwrap().to_u32();
        let mv = Event::zone_move(
            1,
            o,
            pack_dest(zone::graveyard((i % 4) as usize), Pos::Top),
            Cause::Destroy,
        );
        if em::<Undo>(&mut g, &mut d, mv, &[]).is_err() {
            break;
        }
        n += 1;
    }
    let per = g.mark_buffer.head() / n;
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    let _m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::shuffle(1, 0, 0, SourceFlag::Rng),
        &[],
    )
    .unwrap();
    println!(
        "zone moves under one mark: {n} at {per} B; 99-card shuffle {} of 44,664 B",
        g.mark_buffer.head()
    );
    // All 120 moves fit (39 did at 4,088 B); 01 "Bookkeeping worst cases".
    assert_eq!((n, per), (120, 104));
    assert_eq!(g.mark_buffer.head(), 3_208);
}

/// A frame body read from `payload` must fit it.
#[test]
fn a_short_frame_payload_is_refused() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, push(64, 5, 0), &[1, 2]),
        Err(EmitError::BadOperand(K::FramePush))
    );
    assert_eq!(g.control.used, 0);
    assert_eq!(g.control.flags & DECISION_PENDING, 0);
    assert_eq!(frame::HEADER, 8);
}

/// A same-zone move repositions in an ordered zone (library top to
/// bottom), and rolls back byte-equal; in exile only the incarnation moves.
#[test]
fn a_same_zone_move_repositions_in_an_ordered_zone() {
    gx_alloc::alone!();
    let _s = serial();
    let (mut g, mut d) = game();
    let snap = *g;
    let lib = zone::library(0);
    let before = g.zone_slots(lib).to_vec();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let top = g.obj(before[0]).unwrap().to_u32();
    let armed = gx_alloc::check::arm();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::zone_move(1, top, pack_dest(lib, Pos::Bottom), Cause::Effect),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    let after = g.zone_slots(lib).to_vec();
    assert_eq!(after[..9], before[1..]);
    assert_eq!(after[9], before[0]);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap);
}

/// CR 500.1: `TurnBegin` zeroes every seat's
/// this-turn tallies (casts, life, draws), after it keeps the most any one seat cast (CR 603.4) and the attacked-seats masks;
/// the commander casts (CR 903.8, for the game) and the `HISTORY` ids stay.
/// It writes only its write-set, and an undo mark restores it byte-equal.
#[test]
fn turn_begin_resets_this_turn_tallies_and_attacks() {
    gx_alloc::alone!();
    use gx_state::event::tally;
    use gx_state::store::d10_combat::CombatHeader;
    let _s = serial();
    let (mut g, mut d) = game();
    let at = core::mem::offset_of!(CombatHeader, attacked_seats);
    g.history[1][tally::CASTS] = 2;
    g.history[3][tally::CASTS] = 3;
    g.history[2][tally::LIFE_GAINED] = 5;
    g.history[3][tally::FIRST] = 1;
    g.history[0][tally::COMMANDER_CASTS] = 1;
    g.history[0][tally::HISTORY_FROM] = 7;
    // The end of the watch ids and the spare id, the last ones a turn clears.
    g.history[2][48] = 4;
    g.history[2][tally::HISTORY_FROM - 1] = 6;
    g.combat[at + 1] = 1 << 2;
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let before = *g;
    em::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::TurnBegin, 1).with_seat(2),
        &[],
    )
    .unwrap();
    let t = before.touched(&g);
    assert_eq!(
        t & !WRITES[K::TurnBegin as usize],
        0,
        "TurnBegin wrote {t:#x}"
    );
    assert_eq!(g.history[1][tally::CASTS], 0);
    // CR 603.4: the most any one seat cast, read before the tallies cleared.
    assert_eq!(g.header.spells_prev_max, 3);
    assert_eq!(g.history[2][tally::LIFE_GAINED], 0);
    assert_eq!(g.history[3][tally::FIRST], 0);
    assert_eq!(
        g.history[0][tally::COMMANDER_CASTS],
        1,
        "903.8: for the game"
    );
    assert_eq!(g.history[0][tally::HISTORY_FROM], 7);
    assert_eq!((g.history[2][48], g.history[2][59]), (0, 0), "watches and the spare id");
    assert_eq!(g.combat[at + 1], 0, "attacked this turn starts again");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "byte-equal after the rollback");
}

/// CR 603.8: an activated ability leaving the
/// stack does not clear a state trigger's on-the-stack mark that happens
/// to share its source and number (its `stack_ability` is a routine id).
#[test]
fn pop_stack_of_an_activated_ability_keeps_a_state_mark() {
    gx_alloc::alone!();
    use gx_state::event::push_ability::ACTIVATED_FLAG;
    use gx_state::store::d08_triggers::TrigMark;
    let _s = serial();
    let (mut g, mut d) = game();
    stack(&mut g, &mut d);
    let src = g.obj(10).unwrap().to_u32();
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(300)
        .with_b(src)
        .with_c(2)
        .with_flags(ACTIVATED_FLAG);
    let ab = em::<NoJournal>(&mut g, &mut d, push, &[]).unwrap();
    let mut m = TrigMark {
        source: src,
        ability: 2,
        ..TrigMark::ZERO
    };
    m.set_on_stack(1);
    g.trig_records[0] = m;
    g.trig_free[0] &= !1;
    let pop = Event::new(K::PopStack, 1)
        .with_a(ab.to_u32())
        .with_cause(Cause::Resolve as u8);
    em::<NoJournal>(&mut g, &mut d, pop, &[]).unwrap();
    assert!(g.obj(300).is_none());
    assert_eq!(g.trig_free[0] & 1, 0, "the state mark's row stays taken");
    assert_eq!(g.trig_records[0].on_stack(), 1, "603.8: still on the stack");
}

/// Under `Full`, a rollback to a handle no
/// open mark holds (closed already) is `NoMark`, not `Corrupt`, and
/// changes nothing.
#[test]
fn a_full_rollback_to_a_closed_mark_is_no_mark() {
    gx_alloc::alone!();
    use gx_state::event::close_mark;
    use gx_state::journal::Full;
    use gx_state::journal::MarkError;
    let _s = serial();
    let (mut g, mut d) = game();
    let h = open_mark::<Full, (), St>(&mut g, &()).unwrap();
    close_mark(&mut *g, h).unwrap();
    let before = *g;
    let r = rollback::<Full, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]);
    assert_eq!(r, Err(EmitError::Mark(MarkError::NoMark)));
    assert!(*g == before);
}
