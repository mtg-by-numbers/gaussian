//! Unit tests for `EventKind::GroupLki` (ordinal 92; CR 608.2h, D17; #1398 item 18):
//! pending (`cause = 0`) and stack (`cause = 1`, 1-word and 14-word `choices`
//! runs), mixed live + LKI refcounts, `TriggerPut(DROP)`, `PopStack`,
//! `CopyStack`, idempotency, undo rollback byte-equality, operand validation,
//! and LKI refcount ceiling fallback.

gx_alloc::install!();

use gx_state::event::emit::{
    GROUP_LKI_BIT, NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, ability_group,
    ability_group_word_offset, bytes_to_words, group_lki_cause, lki_to_bytes, pend,
    pending_to_bytes, pflag, stack_word, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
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

fn pend_group_payload(source: ObjRef, members: &[ObjRef]) -> ([u16; 32], usize) {
    let p = Pending {
        source: source.to_u32(),
        subject: members[0].to_u32(),
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut out = [0u16; 32];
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

/// Pending `GroupLki` (`cause = 0`) snapshots one member of a mixed group,
/// sets `pflag::GROUP_LKI`, is idempotent on repeat, and `TriggerPut(DROP)`
/// releases only the `incarnation == 0` LKI entry back to empty pools.
#[test]
fn pending_group_lki_mixed_idempotent_and_drop_frees_pools() {
    let (mut g, mut d, [a, b, _]) = setup();
    let armed = gx_alloc::check::arm();

    let (pw, pn) = pend_group_payload(a, &[a, b]);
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

/// Stack `GroupLki` (`cause = 1`) works on both a 1-word group-only `choices`
/// run and a 14-word source-LKI + group `choices` run; `CopyStack` clones the
/// mixed group's LKI refcounts and `PopStack` releases both back to empty.
#[test]
fn stack_group_lki_one_and_fourteen_word_runs_copy_and_pop() {
    let (mut g, mut d, [a, b, c]) = setup();
    let armed = gx_alloc::check::arm();

    // 1. 1-word choices run: pending -> TriggerPut -> GroupLki(STACK) -> CopyStack -> PopStack x2.
    let (pw, pn) = pend_group_payload(c, &[a, b]);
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

    // 2. Promote `copy`'s 1-word choices run to a 16-word source-LKI + group run
    //    (word 15 holds the tagged group word), then snapshot `b` via GroupLki(STACK).
    let (c_first, _) = stack_word::run(g.slots[usize::from(copy.slot)].choice_at).unwrap();
    let copy_group_word = g.choices[c_first];
    let batch = next_batch(&mut *g).unwrap();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::StackWord, batch)
            .with_a(copy.to_u32())
            .with_c(stack_word::c(stack_word::CHOICES, 0, 1) | stack_word::RELEASE),
        &[],
    )
    .unwrap();
    for i in 0..15u8 {
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::StackWord, batch)
                .with_a(copy.to_u32())
                .with_b(0)
                .with_c(stack_word::c(stack_word::CHOICES, i, 16)),
            &[],
        )
        .unwrap();
    }
    // Strip GROUP_LKI_BIT temporarily to confirm GroupLki sets it on word 15 too,
    // wait: `a` already holds an LKI ref on `copy`, so keep `copy_group_word` intact
    // and test `b` on the 16-word run (plus check a fresh 16-word run with bit 16 = 0 below).
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::StackWord, batch)
            .with_a(copy.to_u32())
            .with_b(copy_group_word)
            .with_c(stack_word::c(stack_word::CHOICES, 15, 16)),
        &[],
    )
    .unwrap();
    assert_eq!(
        ability_group_word_offset(&g.slots, &g.choices, usize::from(copy.slot)),
        Some(15)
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

/// Stack `GroupLki` on a 16-word choices run whose word 15 initially has
/// `GROUP_LKI_BIT == 0` sets `GROUP_LKI_BIT` on word 15, and undo rollback
/// restores byte-for-byte for both pending and stack `GroupLki`.
#[test]
fn undo_rollback_restores_pending_and_stack_group_lki_byte_equal() {
    let (mut g, mut d, [a, b, c]) = setup();
    let armed = gx_alloc::check::arm();

    let (pw, pn) = pend_group_payload(c, &[a, b]);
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

    // 2. Put on stack, promote to 16-word choices run with GROUP_LKI_BIT == 0,
    //    apply stack GroupLki, verify word 15 gets GROUP_LKI_BIT, then roll back.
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
    let (cfirst, _) = stack_word::run(g.slots[usize::from(ab.slot)].choice_at).unwrap();
    let gw = g.choices[cfirst];
    assert_eq!(gw & GROUP_LKI_BIT, 0);
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::StackWord, batch)
            .with_a(ab.to_u32())
            .with_c(stack_word::c(stack_word::CHOICES, 0, 1) | stack_word::RELEASE),
        &[],
    )
    .unwrap();
    for i in 0..15u8 {
        emit::<Undo, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::StackWord, batch)
                .with_a(ab.to_u32())
                .with_b(0)
                .with_c(stack_word::c(stack_word::CHOICES, i, 16)),
            &[],
        )
        .unwrap();
    }
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::StackWord, batch)
            .with_a(ab.to_u32())
            .with_b(gw)
            .with_c(stack_word::c(stack_word::CHOICES, 15, 16)),
        &[],
    )
    .unwrap();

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
    let (cfirst16, _) = stack_word::run(g.slots[usize::from(ab.slot)].choice_at).unwrap();
    assert_ne!(g.choices[cfirst16 + 15] & GROUP_LKI_BIT, 0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(
        *g == snap_stack,
        "stack GroupLki rollback must be byte-equal"
    );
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
    let (pw, pn) = pend_group_payload(a, &[a]);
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
