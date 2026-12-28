//! Unit tests for `EventKind::GroupLki` (ordinal 92; CR 608.2h, D17; #1398 item 18):
//! pending (`cause = 0`) and stack (`cause = 1`, 1-word and 14-word `choices`
//! runs), mixed live + LKI refcounts, `TriggerPut(DROP)`, `PopStack`,
//! `CopyStack`, idempotency, undo rollback byte-equality, operand validation,
//! and LKI refcount ceiling fallback.

gx_alloc::install!();

use gx_state::event::emit::{
    GROUP_LKI_BIT, NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, ability_group,
    ability_group_word_offset, bytes_to_words, group_lki_cause, lki_row_counter, lki_to_bytes, pend,
    pending_to_bytes, pflag, stack_word, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::journal::{Capacity, CapacityExceeded, NoJournal, Undo};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos};

type St = n4::Store;
type Dv = n4::Derived;

fn setup() -> (Box<St>, Box<Dv>, [ObjRef; 3]) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let bf = zone::battlefield(4);
    for i in 0..3u16 {
        g.create(i, 100 + i, 0, 0, bf, Pos::Bottom).unwrap();
    }
    let objs = [g.obj(0).unwrap(), g.obj(1).unwrap(), g.obj(2).unwrap()];
    (g, Box::new(Dv::ZERO), objs)
}

/// A run word of up to 32 entries is what it always was; a longer run, which starts at a
/// multiple of 16, has bit 10 set, which no shorter one has.
#[test]
fn a_run_word_names_a_short_and_a_long_run() {
    let entries = gx_state::store::n8::S / 2;
    for first in 0..entries {
        for count in 1..=stack_word::MAX_RUN {
            let at = stack_word::at(first, count);
            assert_eq!(usize::from(at), (first + 1) | (count - 1) << 11);
            assert_eq!(at & 1 << 10, 0);
            assert_eq!(stack_word::run(at), Some((first, count)));
        }
    }
    for first in (0..entries).step_by(stack_word::LONG_STEP) {
        for count in stack_word::MAX_RUN + 1..=stack_word::MAX_GROUP {
            let at = stack_word::at(first, count);
            assert_ne!(at & 1 << 10, 0);
            assert_eq!(stack_word::run(at), Some((first, count)));
        }
    }
    assert_eq!(stack_word::run(0), None);
}

fn lki_words(old: ObjRef, to: u8) -> [u16; TRIG_LKI_WORDS] {
    let mut w = [0u16; TRIG_LKI_WORDS];
    let rec = Lki {
        old: old.to_u32(),
        from: zone::battlefield(4),
        to,
        ..Lki::ZERO
    };
    assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
    w
}

fn pend_group_payload<const W: usize>(source: ObjRef, members: &[ObjRef]) -> ([u16; W], usize) {
    let p = Pending {
        source: source.to_u32(),
        subject: members[0].to_u32(),
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut out = [0u16; W];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut out));
    let mut n = TRIG_RECORD_WORDS;
    out[n] = members.len() as u16;
    n += 1;
    for &m in members {
        let raw = m.to_u32();
        out[n] = raw as u16;
        out[n + 1] = (raw >> 16) as u16;
        n += 2;
    }
    (out, n)
}

fn pools_empty(g: &St) -> (bool, bool, bool) {
    let targets = (0..g.targets.len()).all(|i| zone::bit(&g.targets_free, i));
    let choices = (0..g.choices.len()).all(|i| zone::bit(&g.choices_free, i));
    let lki = (0..g.lki.len()).all(|i| zone::bit(&g.lki_free, i));
    (targets, choices, lki)
}

/// A long run starts at a multiple of 16. In a pool with 45 free entries in one piece, a group
/// of 32 fits; one of 33 does not, since no multiple of 16 has 33 free entries after it: a
/// counted stall that writes nothing. With three more it fits, at 16.
#[test]
fn a_group_past_32_without_a_free_aligned_run_is_a_counted_stall() {
    let run_of = |n: usize, free: core::ops::Range<usize>| {
        let (mut g, mut d, _) = setup();
        for i in 3..36u16 {
            g.create(i, 100 + i, 0, 0, zone::battlefield(4), Pos::Bottom)
                .unwrap();
        }
        for i in (0..g.targets.len()).filter(|i| !free.contains(i)) {
            zone::set_bit(&mut g.targets_free, i, false);
        }
        let members: Vec<ObjRef> = (0..n as u16).map(|i| g.obj(i).unwrap()).collect();
        let (w, len) = pend_group_payload::<128>(members[0], &members);
        let batch = next_batch(&mut *g).unwrap();
        let ev = Event::new(K::TriggerPend, batch).with_cause(pend::GROUP);
        let before = *g;
        let r = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &w[..len]);
        if r.is_err() {
            assert!(*g == before, "a stall writes nothing");
        }
        r.map(|_| {
            let (first, count) = stack_word::run(g.pending[0].group_at).unwrap();
            assert_eq!(g.targets[first..first + count], members[..]);
            (first, count)
        })
    };
    assert_eq!(run_of(32, 1..46), Ok((1, 32)));
    assert_eq!(
        run_of(33, 1..46),
        Err(EmitError::Capacity(CapacityExceeded {
            what: Capacity::Pool,
            need: 33,
            free: 0,
        }))
    );
    assert_eq!(run_of(33, 1..49), Ok((16, 33)));
}

/// Pending `GroupLki` (`cause = 0`) snapshots one member of a mixed group,
/// sets `pflag::GROUP_LKI`, is idempotent on repeat, and `TriggerPut(DROP)`
/// releases only the `incarnation == 0` LKI entry back to empty pools.
#[test]
fn pending_group_lki_mixed_idempotent_and_drop_frees_pools() {
    let (mut g, mut d, [a, b, _]) = setup();
    let armed = gx_alloc::check::arm();

    let (pw, pn) = pend_group_payload::<32>(a, &[a, b]);
    let batch = next_batch(&mut *g).unwrap();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::TriggerPend, batch).with_cause(pend::GROUP),
        &pw[..pn],
    )
    .unwrap();
    assert_eq!(g.pending[0].flags & pflag::GROUP_LKI, 0);
    assert!(pools_empty(&g).2);

    let img_a = lki_words(a, zone::graveyard(0));
    let batch = next_batch(&mut *g).unwrap();
    let ev = Event::new(K::GroupLki, batch)
        .with_cause(group_lki_cause::PENDING)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &img_a).unwrap();

    assert_ne!(g.pending[0].flags & pflag::GROUP_LKI, 0);
    let (first, count) = stack_word::run(g.pending[0].group_at).unwrap();
    assert_eq!(count, 2);
    assert_eq!(
        g.targets[first],
        ObjRef {
            slot: 0,
            incarnation: 0
        }
    );
    assert_eq!(g.targets[first + 1], b);
    assert!(!zone::bit(&g.lki_free, 0));
    assert_eq!(g.lki[0].refs, 1);
    assert_eq!(g.lki[0].old, a.to_u32());

    // Idempotent when member `a` was already swapped to `(0, 0)`.
    let batch = next_batch(&mut *g).unwrap();
    let ev2 = Event::new(K::GroupLki, batch)
        .with_cause(group_lki_cause::PENDING)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev2, &img_a).unwrap();
    assert_eq!(g.lki[0].refs, 1);

    // `TriggerPut(DROP)` releases only the LKI entry and frees the targets run.
    let batch = next_batch(&mut *g).unwrap();
    let drop_ev = Event::new(K::TriggerPut, batch)
        .with_cause(trig_put::DROP)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &drop_ev, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pools_empty(&g), (true, true, true));
}

/// Stack `GroupLki` (`cause = 1`) works on a 1-word group `choices` run (the
/// only shape a group word has, D17: a departed source is an `Lki` row, not a
/// run of `choices`); `CopyStack` clones the mixed group's LKI refcounts and
/// `PopStack` releases both back to empty.
#[test]
fn stack_group_lki_one_word_runs_copy_and_pop() {
    let (mut g, mut d, [a, b, c]) = setup();
    let armed = gx_alloc::check::arm();

    // 1. 1-word choices run: pending -> TriggerPut -> GroupLki(STACK) -> CopyStack -> PopStack x2.
    let (pw, pn) = pend_group_payload::<32>(c, &[a, b]);
    let batch = next_batch(&mut *g).unwrap();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::TriggerPend, batch).with_cause(pend::GROUP),
        &pw[..pn],
    )
    .unwrap();
    let batch = next_batch(&mut *g).unwrap();
    let ab = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::PushAbility, batch)
            .with_seat(0)
            .with_a(10)
            .with_b(c.to_u32())
            .with_c(1),
        &[],
    )
    .unwrap();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::TriggerPut, batch)
            .with_a(ab.to_u32())
            .with_c(0)
            .with_cause(trig_put::PUT),
        &[],
    )
    .unwrap();
    assert_eq!(
        ability_group_word_offset(&g.slots, &g.choices, usize::from(ab.slot)),
        Some(0)
    );
    assert!(
        !ability_group(&g.slots, &g.choices, usize::from(ab.slot))
            .unwrap()
            .1
    );

    let img_a = lki_words(a, zone::graveyard(0));
    let batch = next_batch(&mut *g).unwrap();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::GroupLki, batch)
            .with_b(ab.to_u32())
            .with_cause(group_lki_cause::STACK),
        &img_a,
    )
    .unwrap();
    let (group_at, has_lki) = ability_group(&g.slots, &g.choices, usize::from(ab.slot)).unwrap();
    assert!(has_lki);
    let (first, count) = stack_word::run(group_at).unwrap();
    assert_eq!(count, 2);
    assert_eq!(
        g.targets[first],
        ObjRef {
            slot: 0,
            incarnation: 0
        }
    );
    assert_eq!(g.targets[first + 1], b);
    assert_eq!(g.lki[0].refs, 1);

    // CopyStack clones the mixed group and bumps only `a`'s LKI refcount to 2.
    let batch = next_batch(&mut *g).unwrap();
    let copy = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::CopyStack, batch)
            .with_seat(0)
            .with_a(11)
            .with_b(ab.to_u32()),
        &[],
    )
    .unwrap();
    assert_eq!(g.lki[0].refs, 2);

    // 2. The copy's run is still its one group word; snapshot `b` on it via
    //    GroupLki(STACK).
    assert_eq!(
        ability_group_word_offset(&g.slots, &g.choices, usize::from(copy.slot)),
        Some(0)
    );

    let img_b = lki_words(b, zone::exile(4));
    let batch = next_batch(&mut *g).unwrap();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::GroupLki, batch)
            .with_b(copy.to_u32())
            .with_cause(group_lki_cause::STACK),
        &img_b,
    )
    .unwrap();
    assert_eq!(g.lki[0].refs, 2);
    assert_eq!(g.lki[1].refs, 1);
    assert_eq!(g.lki[1].old, b.to_u32());

    // PopStack both abilities: every LKI row, targets run, and choices run frees cleanly.
    for obj in [copy, ab] {
        let batch = next_batch(&mut *g).unwrap();
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::PopStack, batch)
                .with_a(obj.to_u32())
                .with_cause(Cause::Resolve as u8),
            &[],
        )
        .unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pools_empty(&g), (true, true, true));
}

/// Stack `GroupLki` on a one-word choices run whose group word initially has
/// `GROUP_LKI_BIT == 0` sets `GROUP_LKI_BIT` on it, and undo rollback restores
/// byte-for-byte for both pending and stack `GroupLki`.
#[test]
fn undo_rollback_restores_pending_and_stack_group_lki_byte_equal() {
    let (mut g, mut d, [a, b, c]) = setup();
    let armed = gx_alloc::check::arm();

    let (pw, pn) = pend_group_payload::<32>(c, &[a, b]);
    let batch = next_batch(&mut *g).unwrap();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::TriggerPend, batch).with_cause(pend::GROUP),
        &pw[..pn],
    )
    .unwrap();

    // 1. Rollback pending GroupLki.
    let snap_pend = *g;
    let mark = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let img_a = lki_words(a, zone::graveyard(0));
    let batch = next_batch(&mut *g).unwrap();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::GroupLki, batch)
            .with_cause(group_lki_cause::PENDING)
            .with_c(0),
        &img_a,
    )
    .unwrap();
    assert!(*g != snap_pend);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).unwrap();
    assert!(
        *g == snap_pend,
        "pending GroupLki rollback must be byte-equal"
    );

    // 2. Put on stack (one group word, GROUP_LKI_BIT == 0), apply stack
    //    GroupLki, verify the group word gets GROUP_LKI_BIT, then roll back.
    let batch = next_batch(&mut *g).unwrap();
    let ab = emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::PushAbility, batch)
            .with_seat(0)
            .with_a(10)
            .with_b(c.to_u32())
            .with_c(1),
        &[],
    )
    .unwrap();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::TriggerPut, batch)
            .with_a(ab.to_u32())
            .with_c(0)
            .with_cause(trig_put::PUT),
        &[],
    )
    .unwrap();
    let (cfirst, count) = stack_word::run(g.slots[usize::from(ab.slot)].choice_at).unwrap();
    assert_eq!(count, 1, "one group word");
    assert_eq!(g.choices[cfirst] & GROUP_LKI_BIT, 0);

    let snap_stack = *g;
    let mark = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let batch = next_batch(&mut *g).unwrap();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::GroupLki, batch)
            .with_b(ab.to_u32())
            .with_cause(group_lki_cause::STACK),
        &img_a,
    )
    .unwrap();
    let (after, count) = stack_word::run(g.slots[usize::from(ab.slot)].choice_at).unwrap();
    assert_eq!(count, 1, "the group word is still the run's only word");
    assert_ne!(g.choices[after] & GROUP_LKI_BIT, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(
        *g == snap_stack,
        "stack GroupLki rollback must be byte-equal"
    );
}

/// A member that departs again gives its image up for the new one (CR 608.2h, 702.26d), also when nothing but
/// its counters has changed; the old row is free then, an undo brings it back, and a drop frees the rest.
#[test]
fn a_member_that_departs_again_is_held_as_it_is_now() {
    const KIND: u8 = 12;
    // An image from when it phased out goes to the zone it is in (CR 702.26d).
    let here = zone::battlefield(4);
    let (mut g, mut d, [a, b, _]) = setup();
    let armed = gx_alloc::check::arm();
    let (pw, pn) = pend_group_payload::<32>(a, &[a, b]);
    let batch = next_batch(&mut *g).unwrap();
    let pend = Event::new(K::TriggerPend, batch).with_cause(pend::GROUP);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &pend, &pw[..pn]).unwrap();
    let (first, _) = stack_word::run(g.pending[0].group_at).unwrap();

    let mut leaves = |g: &mut St, to: u8| {
        let batch = next_batch(g).unwrap();
        let ev = Event::new(K::GroupLki, batch).with_cause(group_lki_cause::PENDING);
        emit::<Undo, (), St>(g, &mut d, &mut (), &ev, &lki_words(a, to)).unwrap();
        let used = (0..g.lki.len()).filter(|&i| !zone::bit(&g.lki_free, i)).count();
        let row = g.targets[first];
        assert_eq!((used, row.incarnation), (1, 0));
        let l = g.lki[usize::from(row.slot)];
        assert_eq!((l.old, l.refs), (a.to_u32(), 1));
        (l.to, lki_row_counter(&l, &g.lki_spill, KIND))
    };
    assert_eq!(leaves(&mut g, here), (here, 0));
    for n in [2, 3, 0] {
        g.slots[usize::from(a.slot)].counters_0 = if n == 0 { 0 } else { u32::from(KIND) | n << 8 };
        assert_eq!(leaves(&mut g, here), (here, n));
        assert_eq!(leaves(&mut g, here), (here, n), "told twice");
    }

    let before = *g;
    let mark = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    assert_eq!(leaves(&mut g, zone::graveyard(0)), (zone::graveyard(0), 0));
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).unwrap();
    assert!(*g == before, "the first image is back, byte for byte");

    let batch = next_batch(&mut *g).unwrap();
    let drop = Event::new(K::TriggerPut, batch).with_cause(trig_put::DROP);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &drop, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pools_empty(&g), (true, true, true));
}

/// Operand validation: `img.old == 0`, `incarnation == 0`, short payload,
/// bad `cause`, nonzero unused operand, non-grouped holder, stale pending/stack.
#[test]
fn group_lki_rejects_bad_operands_and_stale_holders() {
    let (mut g, mut d, [a, _, _]) = setup();
    let armed = gx_alloc::check::arm();

    // Non-grouped pending row at index 0.
    let mut p0 = [0u16; TRIG_RECORD_WORDS];
    let p = Pending {
        source: a.to_u32(),
        subject: a.to_u32(),
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut p0));
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &Event::new(K::TriggerPend, 1), &p0)
        .unwrap();

    // Grouped pending row at index 1.
    let (pw, pn) = pend_group_payload::<32>(a, &[a]);
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::TriggerPend, 1).with_cause(pend::GROUP),
        &pw[..pn],
    )
    .unwrap();

    // Non-grouped stack ability.
    let ab = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::PushAbility, 1)
            .with_seat(0)
            .with_a(10)
            .with_b(a.to_u32())
            .with_c(1),
        &[],
    )
    .unwrap();

    let good = lki_words(a, zone::graveyard(0));
    let zero_old = [0u16; TRIG_LKI_WORDS];
    let zero_inc = lki_words(
        ObjRef {
            slot: 3,
            incarnation: 0,
        },
        zone::graveyard(0),
    );

    let bad = Err(EmitError::BadOperand(K::GroupLki));
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2).with_c(1),
            &good[..4]
        )
        .map(|_| ()),
        bad
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2).with_c(1),
            &zero_old
        )
        .map(|_| ()),
        bad
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2).with_c(1),
            &zero_inc
        )
        .map(|_| ()),
        bad
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2).with_cause(2).with_c(1),
            &good
        )
        .map(|_| ()),
        bad
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2).with_b(1).with_c(1),
            &good
        )
        .map(|_| ()),
        bad
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2).with_c(0),
            &good
        )
        .map(|_| ()),
        bad,
        "non-grouped pending row"
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2).with_c(5),
            &good
        )
        .map(|_| ()),
        Err(EmitError::Stale(5)),
        "free pending row"
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2)
                .with_cause(group_lki_cause::STACK)
                .with_b(ab.to_u32())
                .with_c(1),
            &good
        )
        .map(|_| ()),
        bad,
        "stack with nonzero c"
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2)
                .with_cause(group_lki_cause::STACK)
                .with_b(ab.to_u32()),
            &good
        )
        .map(|_| ()),
        bad,
        "non-grouped stack ability"
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2)
                .with_cause(group_lki_cause::STACK)
                .with_b(a.to_u32()),
            &good
        )
        .map(|_| ()),
        bad,
        "non-stack battlefield object"
    );
    let dead = ObjRef {
        slot: ab.slot,
        incarnation: ab.incarnation.wrapping_add(1),
    };
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::GroupLki, 2)
                .with_cause(group_lki_cause::STACK)
                .with_b(dead.to_u32()),
            &good
        )
        .map(|_| ()),
        Err(EmitError::Stale(dead.to_u32())),
        "stale stack object"
    );
    assert_eq!(armed.disarm(), 0);
}
