//! Review fixes in the `SkipNext`, `Shuffle`, keep, `PopStack`, `PushSpell`,
//! `ClearDamage` and counter folds, and the `DamageDealt`, `SeatLeaves` and
//! `GameSetup` folds
//! (docs/hld/03-events-journal.md; CR 120.9, 400.3, 500.11, 601.2a, 613.7c,
//! 704.5b, 733.1, 903.10a).

gx_alloc::install!();

use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitError, Event, EventKind as K, SourceFlag, WRITES, counter, emit, keep, open_mark, rollback,
};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(g, d, &mut (), &ev, p)
}

/// Seat 0 has a 4-card library of its own; slots 4 and 5 are permanents of seats 1 and 2.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(3));
    let mut d = Box::new(Dv::ZERO);
    for i in 0..6u32 {
        let (z, owner) = if i < 4 {
            (zone::library(0), 0)
        } else {
            (zone::battlefield(4), i - 3)
        };
        let ev = Event::zone_move(0, i, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + i) | owner << 24);
        em::<NoJournal>(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

fn obj(g: &St, s: u16) -> u32 {
    g.obj(s).unwrap().to_u32()
}

/// Emits `ev` and checks it wrote only `WRITES[kind]`.
fn checked(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    let before = *g;
    let r = em::<NoJournal>(g, d, ev, &[]);
    let t = before.touched(g);
    let k = ev.event_kind().unwrap();
    assert_eq!(t & !WRITES[k as usize], 0, "{k:?} wrote {t:#x}");
    r
}

/// CR 614.10a: every pending skip is one occurrence the player misses, so the eighth, which the plan can't count,
/// is an error and leaves the seven there are.
#[test]
fn an_eighth_pending_skip_is_an_error_and_never_lost() {
    let (mut g, mut d) = game();
    let one = || Event::new(K::SkipNext, 1).with_seat(1).with_c(4);
    for _ in 0..7 {
        checked(&mut g, &mut d, one()).unwrap();
    }
    let full = em::<NoJournal>(&mut g, &mut d, one(), &[]);
    assert!(matches!(full, Err(EmitError::Capacity(_))), "{full:?}");
    assert_eq!(g.turn_plan.skips[1] >> 12 & 7, 7);
}

/// CR 500.11: a skip is the skipping player's own.
#[test]
fn skip_next_is_per_seat() {
    let (mut g, mut d) = game();
    checked(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1).with_seat(2).with_c(3),
    )
    .unwrap();
    checked(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1).with_seat(1).with_c(0),
    )
    .unwrap();
    assert_eq!(g.turn_plan.skips, [0, 1, 1 << 9, 0, 0, 0, 0, 0]);
    checked(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1)
            .with_seat(2)
            .with_c(3)
            .with_flags(1),
    )
    .unwrap();
    assert_eq!(g.turn_plan.skips, [0, 1, 0, 0, 0, 0, 0, 0]);
    let bad = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1).with_seat(4).with_c(0),
        &[],
    );
    assert_eq!(bad, Err(EmitError::BadOperand(K::SkipNext)));
    let bad_kind = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1).with_seat(0).with_c(7),
        &[],
    );
    assert_eq!(bad_kind, Err(EmitError::BadOperand(K::SkipNext)));
    // CR 725.1, 725.2: kinds 5 (end turn) and 6 (end combat) toggle bit 15 of
    // skips[0] and skips[1] without touching any seat's 3-bit skip counts.
    checked(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1).with_seat(0).with_c(5),
    )
    .unwrap();
    checked(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1).with_seat(0).with_c(6),
    )
    .unwrap();
    assert_eq!(
        g.turn_plan.skips,
        [1 << 15, 1 | (1 << 15), 0, 0, 0, 0, 0, 0]
    );
    checked(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1)
            .with_seat(0)
            .with_c(5)
            .with_flags(1),
    )
    .unwrap();
    checked(
        &mut g,
        &mut d,
        Event::new(K::SkipNext, 1)
            .with_seat(0)
            .with_c(6)
            .with_flags(1),
    )
    .unwrap();
    assert_eq!(g.turn_plan.skips, [0, 1, 0, 0, 0, 0, 0, 0]);
}

/// CR 614.10a: two "skip your next X" effects stack and decrement one at a time,
/// up to seven, and roll back byte-equal under an Undo mark (#870).
#[test]
fn skip_next_stacks_two_occurrences_and_decrements_one_at_a_time() {
    let (mut g, mut d) = game();
    let snap = *g;
    let mark = gx_state::event::open_mark::<gx_state::journal::Undo, _, _>(&mut *g, &()).unwrap();
    let add = Event::new(K::SkipNext, 1).with_seat(2).with_c(2);
    let dec = add.with_flags(1);
    em::<gx_state::journal::Undo>(&mut g, &mut d, add, &[]).unwrap();
    em::<gx_state::journal::Undo>(&mut g, &mut d, add, &[]).unwrap();
    assert_eq!((g.turn_plan.skips[2] >> 6) & 7, 2);
    em::<gx_state::journal::Undo>(&mut g, &mut d, dec, &[]).unwrap();
    assert_eq!((g.turn_plan.skips[2] >> 6) & 7, 1);
    em::<gx_state::journal::Undo>(&mut g, &mut d, dec, &[]).unwrap();
    assert_eq!((g.turn_plan.skips[2] >> 6) & 7, 0);
    // Decrementing at 0 stays at 0; it counts up to 7.
    em::<gx_state::journal::Undo>(&mut g, &mut d, dec, &[]).unwrap();
    assert_eq!((g.turn_plan.skips[2] >> 6) & 7, 0);
    for _ in 0..7 {
        em::<gx_state::journal::Undo>(&mut g, &mut d, add, &[]).unwrap();
    }
    assert_eq!((g.turn_plan.skips[2] >> 6) & 7, 7);
    let mut buf = [Event::ZERO; 16];
    gx_state::event::rollback::<gx_state::journal::Undo, _, _>(
        &mut *g,
        &mut *d,
        &mut (),
        mark,
        &mut buf,
        &[],
    )
    .unwrap();
    assert!(*g == snap);
}

/// A kept shuffle for a seat past N is refused; an empty library's kept
/// shuffle re-emits after rollback whatever its payload offset.
#[test]
fn keep_checks_the_seat_and_an_empty_library() {
    let (mut g, mut d) = game();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let far = Event::shuffle(1, 4, 0, SourceFlag::Tape);
    assert_eq!(
        keep(&mut *g, &[far], &[0, 1]),
        Err(EmitError::BadOperand(K::Shuffle))
    );
    let empty = Event::shuffle(1, 3, 5000, SourceFlag::Tape);
    let payload = [0u16; 5001];
    assert!(keep(&mut *g, &[empty], &payload).unwrap());
    let mut keeps = [Event::ZERO; 2];
    let n = rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut keeps, &[]).unwrap();
    assert_eq!(n, 1);
}

/// A keep record that fails to re-emit leaves none of the keeps folded.
#[test]
fn a_failed_keep_re_emit_folds_no_keep() {
    let (mut g, mut d) = game();
    let outer = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let inner = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let a = obj(&g, 4);
    assert!(keep(&mut *g, &[Event::tap(1, a), Event::tap(1, 0xdead)], &[]).unwrap());
    let after_inner = *g;
    let mut keeps = [Event::ZERO; 4];
    let r = rollback::<Undo, (), St>(&mut g, &mut d, &mut (), inner, &mut keeps, &[]);
    assert!(r.is_err());
    assert_eq!(
        g.slots[4].status & zone::status::TAPPED,
        0,
        "the first keep is undone"
    );
    let _ = after_inner;
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), outer, &mut [], &[]).unwrap();
}

/// `PopStack` takes only an ability; a spell is refused. `PushSpell`
/// records its routine and a non-owner caster as controller.
#[test]
fn push_spell_and_pop_stack() {
    let (mut g, mut d) = game();
    let a = obj(&g, 4);
    let spell = Event::new(K::PushSpell, 1)
        .with_a(a)
        .with_b(77)
        .with_seat(3);
    let r = checked(&mut g, &mut d, spell).unwrap();
    let sl = g.slots[r.slot as usize];
    assert_eq!((sl.stack_ability, sl.controller(), sl.owner()), (77, 3, 1));
    let pop = Event::new(K::PopStack, 1)
        .with_a(r.to_u32())
        .with_cause(Cause::Resolve as u8);
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, pop, &[]),
        Err(EmitError::BadOperand(K::PopStack))
    );
    let big = Event::new(K::PushSpell, 1)
        .with_a(obj(&g, 5))
        .with_b(1 << 20);
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, big, &[]),
        Err(EmitError::BadOperand(K::PushSpell))
    );
}

/// A keyword counter goes to the spill pool with the next timestamp (CR 613.7c).
#[test]
fn keyword_counters_take_a_timestamp() {
    let (mut g, mut d) = game();
    let a = obj(&g, 4);
    let ts = g.header.next_ts;
    let kw = counter::KEYWORD_FROM as u32 + 1;
    checked(
        &mut g,
        &mut d,
        Event::new(K::AddCounters, 1).with_a(a).with_c(kw | 1 << 8),
    )
    .unwrap();
    let sl = g.slots[4];
    assert_eq!(sl.counters_0, 0, "never inline");
    let cell = g.counter_spill[sl.spill as usize];
    assert_eq!((cell.cell & 0xff, cell.stamp), (kw, ts));
    assert_eq!(g.header.next_ts, ts + 1);
}

/// A shuffle writes neither owner nor controller, and refuses a library
/// holding another player's card (CR 400.3).
#[test]
fn shuffle_keeps_owner_and_controller() {
    let (mut g, mut d) = game();
    let order = [3u16, 2, 1, 0];
    let ev = Event::shuffle(1, 0, 0, SourceFlag::Tape);
    let before = *g;
    em::<NoJournal>(&mut g, &mut d, ev, &order).unwrap();
    assert_eq!(before.touched(&g) & !WRITES[K::Shuffle as usize], 0);
    g.slots[0].set_owner(2);
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, ev, &order),
        Err(EmitError::BadOperand(K::Shuffle))
    );
}

/// `ClearDamage` b removes that much; 0 removes all.
#[test]
fn clear_damage_takes_an_amount() {
    let (mut g, mut d) = game();
    let a = obj(&g, 4);
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::MarkDamage, 1).with_a(a).with_c(5),
        &[],
    )
    .unwrap();
    checked(
        &mut g,
        &mut d,
        Event::new(K::ClearDamage, 1).with_a(a).with_b(2),
    )
    .unwrap();
    assert_eq!(g.slots[4].damage, 3);
    checked(&mut g, &mut d, Event::new(K::ClearDamage, 1).with_a(a)).unwrap();
    assert_eq!(g.slots[4].damage, 0);
}

/// Combat damage from a commander to a player adds up and rolls back (CR
/// 903.10a); other damage writes nothing.
#[test]
fn damage_dealt_counts_commander_damage() {
    let (mut g, mut d) = game();
    g.slots[4].cmdr = 1;
    let src = obj(&g, 4);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    for _ in 0..2 {
        em::<Undo>(
            &mut g,
            &mut d,
            Event::new(K::DamageDealt, 1)
                .with_a(src)
                .with_b(2)
                .with_c(7)
                .with_flags(gx_state::event::emit::DEALT_COMBAT),
            &[],
        )
        .unwrap();
    }
    // Victim 2, owner seat 1's first commander: 2 x 2N + 2 x 1 + 0.
    assert_eq!(g.cmd_damage[2][2], 14);
    let other = Event::new(K::DamageDealt, 1)
        .with_a(obj(&g, 5))
        .with_b(2)
        .with_c(7);
    checked(&mut g, &mut d, other).unwrap();
    assert_eq!(g.cmd_damage[2], [0, 0, 14, 0, 0, 0, 0, 0]);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap);
}

/// A third commander index (`cmdr` 3) is refused: each owner has two cells
/// (CR 903.10a), and index 3 would write the next seat's first cell
/// (CR 903.10a).
#[test]
fn damage_dealt_refuses_a_third_commander_index() {
    let (mut g, mut d) = game();
    g.slots[4].cmdr = 3;
    let src = obj(&g, 4);
    let snap = *g;
    let ev = Event::new(K::DamageDealt, 1)
        .with_a(src)
        .with_b(2)
        .with_c(7)
        .with_flags(gx_state::event::emit::DEALT_COMBAT);
    assert!(em::<Undo>(&mut g, &mut d, ev, &[]).is_err());
    assert!(*g == snap, "nothing written");
}

/// A seat that leaves loses its drew-from-empty flag (704.5b); `GameSetup`
/// writes the seat count, starting seat and format.
#[test]
fn seat_leaves_and_game_setup() {
    let (mut g, mut d) = game();
    g.seats[1].flags |= zone::DREW_EMPTY;
    checked(&mut g, &mut d, Event::new(K::SeatLeaves, 1).with_b(0b10)).unwrap();
    assert_eq!(g.seats[1].flags & zone::DREW_EMPTY, 0);
    checked(
        &mut g,
        &mut d,
        Event::new(K::GameSetup, 1).with_seat(2).with_c(4 | 9 << 8),
    )
    .unwrap();
    let f = g.header.seat_fields;
    assert_eq!((f[0], f[1], f[6]), (4, 2, 9));
    let bad = Event::new(K::GameSetup, 1).with_seat(4).with_c(4);
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, bad, &[]),
        Err(EmitError::BadOperand(K::GameSetup))
    );
}
