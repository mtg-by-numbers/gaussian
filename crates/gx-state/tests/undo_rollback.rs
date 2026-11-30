//! Rollback to an undo mark through `emit`'s journal: byte-equal stores,
//! forks mid-mark, capacity stalls, keep records, and seeded random sequences
//! (docs/hld/03-events-journal.md "Undo marks", "Scenarios", "Invariants and
//! verify"; D6, D11; CR 734.1; issues #22, #37).

gx_alloc::install!();

use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitDerived, EmitError, Event, EventKind, Purpose, SourceFlag, WRITES, close_mark, emit, facet,
    keep, open_mark, rollback,
};
use gx_state::journal::{Capacity, NoJournal, Undo};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em<J: gx_state::journal::Journal>(
    g: &mut St,
    d: &mut Dv,
    ev: Event,
) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(g, d, &mut (), &ev, &[])
}

fn game(seed: u64) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut d = Box::new(Dv::ZERO);
    let mut slot = 0u16;
    for s in 0..4u8 {
        for (z, k) in [(zone::library(s as usize), 12), (zone::hand(s as usize), 3)] {
            for _ in 0..k {
                let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b(slot as u32 | (s as u32) << 24);
                em::<NoJournal>(&mut g, &mut d, ev).unwrap();
                slot += 1;
            }
        }
    }
    for i in 0..6 {
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b((500 + i) | ((i % 4) << 24));
        em::<NoJournal>(&mut g, &mut d, ev).unwrap();
        slot += 1;
    }
    (g, d)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).map_or(0, |r| r.to_u32())
}

fn gens(d: &mut Dv) -> [u32; 64] {
    let r = d.regions();
    core::array::from_fn(|i| r.generation(i))
}

/// 03's scenario: cast, pay half the cost, find the target illegal; rollback
/// gives a byte-equal store under `NoJournal`, and the restored facets are
/// dirty with higher generations (CR 734.1, D6, D11).
#[test]
fn a_rolled_back_cast_leaves_a_byte_equal_store() {
    let (mut g, mut d) = game(1);
    g.control.top = 12;
    g.control.used = 40;
    g.control.seat = 2;
    let snap = *g;
    let (spell, land_a, land_b) = (12u16, 60u16, 61u16);
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    // The Cast frame grows the control stack; rollback returns its bytes.
    g.control.used = 64;
    g.control.depth = 3;
    let (a, l1, l2) = (obj(&g, spell), obj(&g, land_a), obj(&g, land_b));
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(EventKind::PushSpell, 1).with_a(a),
    )
    .unwrap();
    em::<NoJournal>(&mut g, &mut d, Event::tap(2, l1)).unwrap();
    em::<NoJournal>(&mut g, &mut d, Event::lose_life(2, 0, 2, 0)).unwrap();
    let g_tap = gens(&mut d)[facet::bit::TAPPED as usize];
    assert!(*g != snap);
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "rollback is byte-equal");
    let _ = l2;
    assert!(
        gens(&mut d)[facet::bit::TAPPED as usize] > g_tap,
        "generations only go up"
    );
    assert_ne!(d.regions().dirty_slot(land_a as usize) & facet::TAPPED, 0);
    assert_ne!(d.regions().dirty_seat(0) & facet::LIFE, 0);
}

/// Fork mid-cast with the mark open; roll back one branch, then the other:
/// both are byte-equal to the store at the mark (D6, 03 "Scenarios").
#[test]
fn a_fork_mid_mark_rolls_back_on_both_branches() {
    let (mut g, mut d) = game(2);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let (a, b) = (obj(&g, 60), obj(&g, 61));
    em::<Undo>(&mut g, &mut d, Event::tap(1, a)).unwrap();
    em::<Undo>(&mut g, &mut d, Event::gain_life(1, 1, 4, 0)).unwrap();
    let (mut f, mut fd) = (Box::new(*g), Box::new(*d));
    let armed = gx_alloc::check::arm();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::zone_move(
            2,
            b,
            pack_dest(zone::graveyard(1), Pos::Top),
            Cause::Destroy,
        ),
    )
    .unwrap();
    em::<Undo>(
        &mut f,
        &mut fd,
        Event::new(EventKind::AddCounters, 2)
            .with_a(b)
            .with_c(1 | 3 << 8),
    )
    .unwrap();
    em::<Undo>(&mut f, &mut fd, Event::shuffle(2, 3, 0, SourceFlag::Rng)).unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap);
    rollback::<Undo, (), St>(&mut f, &mut fd, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*f == snap);
}

/// A cast whose records pass the mark buffer: `CapacityExceeded{undo}`, the
/// failing emit changes nothing, no fork; rollback still restores (D6).
#[test]
fn mark_buffer_overflow_is_a_capacity_stall() {
    let (mut g, mut d) = game(3);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let mut stalled = false;
    // 44,664 B of records hold 429 moves at 104 B (01): 1,000 overflow it.
    for i in 0..1_000u32 {
        let s = 60 + (i % 6) as u16;
        let to = if i % 2 == 0 {
            zone::exile(4)
        } else {
            zone::battlefield(4)
        };
        let ev = Event::zone_move(1, obj(&g, s), pack_dest(to, Pos::Bottom), Cause::Effect);
        let before = *g;
        match em::<Undo>(&mut g, &mut d, ev) {
            Ok(_) => {}
            Err(EmitError::Capacity(c)) => {
                assert_eq!(c.what, Capacity::Undo);
                assert!(*g == before, "a stalled emit changes nothing");
                stalled = true;
                break;
            }
            Err(e) => panic!("{e:?}"),
        }
    }
    assert!(stalled);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap);
}

/// Keep records: a library shuffle by a mana ability is not reversed; rollback
/// restores the bytes, then re-emits the kept events in order (CR 734.1). The
/// kept shuffle keeps its order, recorded in the mark buffer: it is not
/// redrawn from the restored generator, which stays as it was at the mark.
#[test]
fn keep_records_are_re_emitted_after_rollback() {
    let (mut g, mut d) = game(4);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let a = obj(&g, 60);
    em::<Undo>(&mut g, &mut d, Event::tap(1, a)).unwrap();
    let mut order = [0u16; 12];
    Rng::new(g.rng().unwrap()).shuffle(&mut order).unwrap();
    let sh = Event::shuffle(2, 1, 0, SourceFlag::Rng);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &sh, &order).unwrap();
    assert!(keep(&mut *g, &[sh], &order).unwrap());
    em::<Undo>(&mut g, &mut d, Event::lose_life(3, 0, 1, 0)).unwrap();
    let mut keeps = [Event::ZERO; 4];
    let armed = gx_alloc::check::arm();
    let n = rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    // The kept shuffle is re-emitted as a batch of one with a fresh id: the
    // rollback gave its old id back (#486), so the id is the mark's
    // `batch_next`, taken through `next_batch` as any batch takes one.
    let (mut want, mut wd) = (Box::new(snap), Box::new(Dv::ZERO));
    let fresh = gx_state::event::next_batch(&mut *want).unwrap();
    let tape = Event {
        batch: fresh,
        ..sh.with_flags(SourceFlag::Tape as u8)
    };
    assert_eq!((n, keeps[0]), (1, tape));
    emit::<NoJournal, (), St>(&mut want, &mut wd, &mut (), &tape, &order).unwrap();
    assert!(
        *g == *want,
        "only the kept shuffle remains, generator as at the mark"
    );
}

/// Nested marks: rolling back the inner one leaves the outer one's work; the outer one undoes all.
#[test]
fn nested_marks_roll_back_in_order() {
    let (mut g, mut d) = game(5);
    let s0 = *g;
    let outer = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em::<Undo>(&mut g, &mut d, Event::gain_life(1, 2, 7, 0)).unwrap();
    let s1 = *g;
    let inner = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let a = obj(&g, 61);
    em::<Undo>(
        &mut g,
        &mut d,
        Event::zone_move(2, a, pack_dest(zone::hand(1), Pos::Top), Cause::Effect),
    )
    .unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), inner, &mut [], &[]).unwrap();
    assert!(*g == s1);
    let inner = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em::<Undo>(&mut g, &mut d, Event::tap(3, a)).unwrap();
    close_mark(&mut *g, inner).unwrap();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), outer, &mut [], &[]).unwrap();
    assert!(*g == s0);
}

/// A small seeded generator for the test's event choices (not the engine's).
struct Pick(u64);
impl Pick {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A random event of a folded kind against the current store; some are
/// deliberately bad (stale refs, empty draws) and must change nothing.
fn random_event(g: &St, p: &mut Pick) -> Event {
    let live: u16 = loop {
        let s = p.below(80) as u16;
        if g.obj(s).is_some() || p.below(8) == 0 {
            break s;
        }
    };
    let a = obj(g, live);
    let seat = p.below(4) as u8;
    let owner = g.slots[live as usize].owner() as usize;
    match p.below(17) {
        0 | 1 => {
            let to = match p.below(6) {
                0 => zone::library(owner),
                1 => zone::hand(owner),
                2 => zone::graveyard(owner),
                3 => zone::battlefield(4),
                4 => zone::exile(4),
                _ => zone::stack(4),
            };
            let pos = match p.below(3) {
                0 => Pos::Top,
                1 => Pos::Bottom,
                _ => Pos::FromTop(p.below(5) as u16),
            };
            let cause = [
                Cause::Effect,
                Cause::Destroy,
                Cause::Discard,
                Cause::Mill,
                Cause::Exile,
            ][p.below(5) as usize];
            Event::zone_move(1, a, pack_dest(to, pos), cause)
        }
        2 => {
            let top = g.zone_slots(zone::library(seat as usize)).first().copied();
            Event::draw(1, seat, top.map_or(0, |t| obj(g, t)))
        }
        3 => Event::new(EventKind::PushSpell, 1).with_a(a),
        4 => Event::tap(1, a),
        5 => Event::untap(1, a),
        6 => Event::gain_life(1, seat, p.below(9) as u32, 0),
        7 => Event::lose_life(1, seat, p.below(9) as u32, 0),
        8 => Event::new(EventKind::MarkDamage, 1)
            .with_a(a)
            .with_c(p.below(6) as u32)
            .with_flags(p.below(2) as u8),
        9 => Event::new(EventKind::ClearDamage, 1).with_a(a),
        10 | 11 => {
            let k = if p.below(3) == 0 {
                EventKind::RemoveCounters
            } else {
                EventKind::AddCounters
            };
            let ev = Event::new(k, 1)
                .with_a(a)
                .with_c((1 + p.below(6) as u32) | ((1 + p.below(4) as u32) << 8));
            if p.below(5) == 0 {
                ev.with_seat(seat)
                    .with_c((1 + p.below(3) as u32) | (2 << 8))
            } else {
                ev
            }
        }
        12 => {
            let mut r = Rng::new(g.rng().unwrap());
            let v = r.chance(Purpose::Die, 6).unwrap();
            Event::chance(1, Purpose::Die, 6, v, SourceFlag::Rng)
        }
        13 => Event::shuffle(1, seat, 0, SourceFlag::Rng),
        14 => Event::new(
            if p.below(2) == 0 {
                EventKind::Designate
            } else {
                EventKind::Undesignate
            },
            1,
        )
        .with_seat(seat)
        .with_c(p.below(3) as u32),
        15 => Event::new(EventKind::Tally, 1)
            .with_seat(seat)
            .with_c((5 + p.below(40) as u32) | (1 << 8)),
        _ => {
            if g.obj(live).is_none() {
                Event::zone_move(
                    1,
                    live as u32,
                    pack_dest(zone::battlefield(4), Pos::Bottom),
                    Cause::Create,
                )
                .with_b(900 | (seat as u32) << 24)
            } else {
                Event::zone_move(1, a, pack_dest(zone::NONE, Pos::Top), Cause::Cease)
            }
        }
    }
}

/// #22: seeded random sequences of 1,000 supported events, emitted under
/// marks (nested at random) and rolled back, give identical store bytes; every
/// fold keeps to its write-set, a failed emit changes nothing, and no
/// generation ever goes down (D6, D11, 03 "Invariants and verify").
#[test]
fn random_sequences_roll_back_to_identical_bytes() {
    for seed in 1..=3u64 {
        let (mut g, mut d) = game(seed);
        let mut p = Pick(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let (mut snap, mut inner_snap) = (Box::new(*g), Box::new(*g));
        let mut before = Box::new(*g);
        let (mut emitted, mut folded, mut rounds) = (0u32, 0u32, 0u32);
        let armed = gx_alloc::check::arm();
        while emitted < 1000 {
            *snap = *g;
            let g0 = gens(&mut d);
            let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
            let len = 1 + p.below(30) as u32;
            let mut inner = None;
            for i in 0..len {
                if inner.is_none() && i == len / 2 && p.below(3) == 0 {
                    *inner_snap = *g;
                    inner = open_mark::<Undo, (), St>(&mut g, &()).ok();
                }
                let ev = random_event(&g, &mut p);
                *before = *g;
                emitted += 1;
                match em::<Undo>(&mut g, &mut d, ev) {
                    Ok(_) => {
                        folded += 1;
                        let t = before.touched(&g);
                        assert_eq!(
                            t & !WRITES[ev.kind as usize],
                            0,
                            "seed {seed}: kind {} wrote {t:#x}",
                            ev.kind
                        );
                    }
                    Err(EmitError::Capacity(_)) => {
                        assert!(*g == *before);
                        break;
                    }
                    Err(_) => assert!(
                        *g == *before,
                        "seed {seed}: failed kind {} changed the store",
                        ev.kind
                    ),
                }
            }
            if let Some(h) = inner {
                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
                assert!(*g == *inner_snap, "seed {seed}: inner rollback");
            }
            rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
            assert!(
                *g == *snap,
                "seed {seed}, round {rounds}: rollback is byte-equal"
            );
            let g1 = gens(&mut d);
            assert!(g0.iter().zip(g1.iter()).all(|(a, b)| b >= a));
            // Move the game on without a mark, so later rounds start elsewhere.
            for _ in 0..p.below(6) {
                let ev = random_event(&g, &mut p);
                let _ = em::<NoJournal>(&mut g, &mut d, ev);
            }
            rounds += 1;
        }
        assert_eq!(armed.disarm(), 0);
        assert!(
            folded > 400,
            "seed {seed}: only {folded} of {emitted} folded"
        );
    }
}
