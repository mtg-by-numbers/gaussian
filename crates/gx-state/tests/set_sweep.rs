//! The stale-slot sweep of the `Resolve` frame's set tail (02 "Set
//! registers", 04 "Data"; CR 400.7, 400.7j; D6): a fold that gives a slot a
//! new incarnation clears its bit in every set register, or sets it in the
//! collect register for the collect batch, and saves the prior byte under an
//! open mark, so rollback is byte-equal.

gx_alloc::install!();

use gx_state::event::emit::{
    COLLECT_DAMAGED, COLLECT_NO_EXTRA, COLLECT_NONE, CREATE_EXTRA, CREATE_TOKEN, NO_BODY, NO_COLLECT, RESOLVE_KIND,
    enter_face, frame_bytes, frame_set, set_tail,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal};
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(g, d, &mut (), &ev, &[])
}

fn set(g: &mut St, d: &mut Dv, at: usize, width: usize, v: u64) {
    let ev = Event::new(K::FrameSet, 0)
        .with_b(v as u32)
        .with_a((v >> 32) as u32)
        .with_c(frame_set(at as u16, width));
    em::<NoJournal>(g, d, ev).unwrap();
}

/// Two battlefield permanents and a `Resolve` frame with k = 2 above a
/// 16-byte bottom frame; returns the tail offset and the two objects.
fn game() -> (Box<St>, Box<Dv>, usize, [ObjRef; 2]) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut o = [ObjRef::NONE; 2];
    for (i, r) in o.iter_mut().enumerate() {
        let ev = Event::zone_move(
            0,
            9 + i as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100);
        *r = em::<NoJournal>(&mut g, &mut d, ev).unwrap();
    }
    let s = g.slots.len();
    let push = |size: usize, kind: u8| {
        Event::new(K::FramePush, 1)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0))
    };
    em::<NoJournal>(&mut g, &mut d, push(16, 0)).unwrap();
    let size = FrameResolve::SIZE + set_tail::SETS + 2 * (s / 8);
    em::<NoJournal>(&mut g, &mut d, push(size, RESOLVE_KIND)).unwrap();
    let t = 16 + FrameResolve::SIZE;
    set(&mut g, &mut d, t + set_tail::K, 1, 2);
    set(
        &mut g,
        &mut d,
        t + set_tail::COLLECT,
        1,
        u64::from(COLLECT_NONE),
    );
    (g, d, t, o)
}

fn bit(g: &St, t: usize, i: usize, si: u16) -> bool {
    let at = t + set_tail::SETS + i * (g.slots.len() / 8) + si as usize / 8;
    g.frames[at] & (1 << (si % 8)) != 0
}

/// A member that moves leaves every set (400.7), under a mark: rollback
/// restores the bits byte-equal (D6).
#[test]
fn a_move_clears_the_slot_in_every_set_and_rolls_back() {
    let (mut g, mut d, t, [a, b]) = game();
    let len = g.slots.len() / 8;
    for i in 0..2 {
        let at = t + set_tail::SETS + i * len + a.slot as usize / 8;
        let v = 1u64 << (a.slot % 8) | 1u64 << (b.slot % 8);
        set(&mut g, &mut d, at, 1, v);
    }
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let to = pack_dest(zone::graveyard(0), Pos::Top);
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(1, a.to_u32(), to, Cause::Destroy),
    )
    .unwrap();
    assert!(!bit(&g, t, 0, a.slot) && !bit(&g, t, 1, a.slot), "400.7");
    assert!(bit(&g, t, 0, b.slot) && bit(&g, t, 1, b.slot), "b stays");
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// The collect register of the collect batch sets the moved slot's bit
/// (400.7j); another batch, or another register, clears it.
#[test]
fn the_collect_batch_sets_the_bit() {
    let (mut g, mut d, t, [a, b]) = game();
    set(&mut g, &mut d, t + set_tail::COLLECT, 1, 1);
    set(&mut g, &mut d, t + set_tail::BATCH, 4, 7);
    let armed = gx_alloc::check::arm();
    let to = pack_dest(zone::exile(4), Pos::Top);
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(7, a.to_u32(), to, Cause::Exile),
    )
    .unwrap();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(8, b.to_u32(), to, Cause::Exile),
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(
        bit(&g, t, 1, a.slot) && !bit(&g, t, 0, a.slot),
        "collected in s1"
    );
    assert!(!bit(&g, t, 1, b.slot), "another batch is not collected");
}

/// A `Cause::Destroy` move carrying `NO_COLLECT` is not collected into the
/// collect register even in the collect batch, still clears other sets
/// (CR 400.7), and rolls back byte-equally (D6).
#[test]
fn no_collect_destroy_move_is_skipped_and_rolls_back() {
    let (mut g, mut d, t, [a, b]) = game();
    set(&mut g, &mut d, t + set_tail::COLLECT, 1, 1);
    set(&mut g, &mut d, t + set_tail::BATCH, 4, 7);
    let at0 = t + set_tail::SETS + b.slot as usize / 8;
    set(&mut g, &mut d, at0, 1, 1u64 << (b.slot % 8));
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let to = pack_dest(zone::graveyard(0), Pos::Top);
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(7, a.to_u32(), to, Cause::Destroy),
    )
    .unwrap();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(7, b.to_u32(), to, Cause::Destroy).with_flags(NO_COLLECT),
    )
    .unwrap();
    assert!(bit(&g, t, 1, a.slot), "original member collected");
    assert!(!bit(&g, t, 1, b.slot), "NO_COLLECT member not collected");
    assert!(!bit(&g, t, 0, b.slot), "CR 400.7: cleared from other set");
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// A `Cause::Create` token carrying `CREATE_EXTRA` sets `status::TOKEN` (never
/// `status::COPY`), is skipped when the collect byte carries `COLLECT_NO_EXTRA`
/// (even with `CREATE_TAPPED`), is still collected by a plain collect byte, and
/// rolls back byte-equally (D6, CR 614.1a, 111.1).
#[test]
fn collect_no_extra_skips_extra_tokens_and_rolls_back() {
    let (mut g, mut d, t, _) = game();
    let bf = pack_dest(zone::battlefield(4), Pos::Top);
    set(
        &mut g,
        &mut d,
        t + set_tail::COLLECT,
        1,
        u64::from(1 | COLLECT_NO_EXTRA),
    );
    set(&mut g, &mut d, t + set_tail::BATCH, 4, 9);
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let orig = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(9, 20 | (100 << 16), bf, Cause::Create)
            .with_b(100)
            .with_flags(CREATE_TOKEN),
    )
    .unwrap();
    let extra = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(9, 21 | (100 << 16), bf, Cause::Create)
            .with_b(100)
            .with_flags(CREATE_EXTRA | enter_face::CREATE_TAPPED),
    )
    .unwrap();
    assert!(bit(&g, t, 1, orig.slot), "original token collected");
    assert!(!bit(&g, t, 1, extra.slot), "CREATE_EXTRA token skipped");
    let st = g.slots[usize::from(extra.slot)].status;
    assert_ne!(st & zone::status::TOKEN, 0, "still a token");
    assert_eq!(st & zone::status::COPY, 0, "never a card/spell copy");
    assert_ne!(st & zone::status::TAPPED, 0, "CREATE_TAPPED still applies");
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
    // Plain collect (without COLLECT_NO_EXTRA) still collects CREATE_EXTRA.
    set(&mut g, &mut d, t + set_tail::COLLECT, 1, 1);
    set(&mut g, &mut d, t + set_tail::BATCH, 4, 10);
    let kept = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(10, 22 | (100 << 16), bf, Cause::Create)
            .with_b(100)
            .with_flags(CREATE_EXTRA),
    )
    .unwrap();
    assert!(bit(&g, t, 1, kept.slot), "plain collect keeps CREATE_EXTRA");
}

/// A register that collects what the batch deals damage to takes the recipient of each row written, where
/// it is (CR 120.3, 608.2c): not one dealt 0, not one of another batch, and not what the batch moves. The
/// other registers keep their members, and rollback is byte-equal (D6).
#[test]
fn the_damaged_objects_of_the_collect_batch_are_members() {
    let hit = |batch: u16, from: ObjRef, to: ObjRef, n: u32| {
        Event::new(K::DamageDealt, batch)
            .with_a(from.to_u32())
            .with_b(to.to_u32())
            .with_c(n)
    };
    let (mut g, mut d, t, [a, b]) = game();
    set(&mut g, &mut d, t + set_tail::BATCH, 4, 7);
    let at0 = t + set_tail::SETS + b.slot as usize / 8;
    set(&mut g, &mut d, at0, 1, 1u64 << (b.slot % 8));
    // The register takes what the batch moves: damage is nothing to it.
    set(&mut g, &mut d, t + set_tail::COLLECT, 1, 1);
    em::<NoJournal>(&mut g, &mut d, hit(7, a, b, 2)).unwrap();
    assert!(!bit(&g, t, 1, b.slot), "a set of moved objects");
    let what = u64::from(COLLECT_DAMAGED | 1);
    set(&mut g, &mut d, t + set_tail::COLLECT, 1, what);
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    em::<NoJournal>(&mut g, &mut d, hit(7, a, b, 0)).unwrap();
    em::<NoJournal>(&mut g, &mut d, hit(8, a, b, 2)).unwrap();
    assert!(!bit(&g, t, 1, b.slot), "nothing dealt, or another batch");
    em::<NoJournal>(&mut g, &mut d, hit(7, a, b, 2)).unwrap();
    assert!(bit(&g, t, 1, b.slot) && bit(&g, t, 0, b.slot), "a member");
    assert!(!bit(&g, t, 1, a.slot), "the source is none");
    let to = pack_dest(zone::graveyard(0), Pos::Top);
    for o in [a, b] {
        let gone = Event::zone_move(7, o.to_u32(), to, Cause::Destroy);
        em::<NoJournal>(&mut g, &mut d, gone).unwrap();
        assert!(!bit(&g, t, 1, o.slot) && !bit(&g, t, 0, o.slot), "400.7");
    }
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// Beside the set, the frame keeps the seats the collect batch dealt damage to and the damage in all
/// (CR 120.3, 120.8): rows of another batch add nothing, and rollback is byte-equal (D6).
#[test]
fn the_damage_of_the_collect_batch_is_counted_with_the_seats_it_hit() {
    let hit = |batch: u16, from: ObjRef, to: u32, n: u32| {
        Event::new(K::DamageDealt, batch)
            .with_a(from.to_u32())
            .with_b(to)
            .with_c(n)
    };
    let (mut g, mut d, t, [a, b]) = game();
    set(&mut g, &mut d, t + set_tail::BATCH, 4, 7);
    let what = u64::from(COLLECT_DAMAGED | 1);
    set(&mut g, &mut d, t + set_tail::COLLECT, 1, what);
    let read = |g: &St| {
        let sum = &g.frames[t + set_tail::DEALT..t + set_tail::DEALT + 4];
        let sum = u32::from_le_bytes(sum.try_into().unwrap());
        (g.frames[t + set_tail::HURT], sum)
    };
    let snap = *g;
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    em::<NoJournal>(&mut g, &mut d, hit(7, a, 3, 2)).unwrap();
    assert_eq!(read(&g), (0b1000, 2), "a player");
    em::<NoJournal>(&mut g, &mut d, hit(7, a, b.to_u32(), 5)).unwrap();
    em::<NoJournal>(&mut g, &mut d, hit(7, a, 0, 1)).unwrap();
    assert_eq!(read(&g), (0b1001, 8), "a creature adds to the sum alone");
    em::<NoJournal>(&mut g, &mut d, hit(8, a, 1, 4)).unwrap();
    em::<NoJournal>(&mut g, &mut d, hit(7, a, 1, 0)).unwrap();
    assert_eq!(read(&g), (0b1001, 8), "another batch, or none dealt");
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "byte-equal after rollback");
}
