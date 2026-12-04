//! `LibraryRandomBottom` (CR 401.4, 701.20d) puts the listed cards on the
//! bottom in listed order and keeps every other card's relative order, the
//! same through the plain fold and through a journalled one, whose rollback is
//! byte-equal (the journalled position of each card is its place when its turn
//! comes). Checked against the one-card-at-a-time rotation it replaced,
//! over seeded random subsets up to the whole library.

gx_alloc::install!();

use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const LIB: u32 = 150;

fn board() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    for slot in 0..LIB {
        let ev = Event::zone_move(
            0,
            slot,
            pack_dest(zone::library(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(slot);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    (g, d)
}

/// The rotation the fold used before: each listed card to the end in turn.
fn reference(lib: &[u16], words: &[u16]) -> Vec<u16> {
    let mut seg = lib.to_vec();
    for &w in words {
        let q = seg.iter().position(|&x| x == w).unwrap();
        seg[q..].rotate_left(1);
    }
    seg
}

/// A seeded subset of the library of `n` distinct slots in random order.
fn pick(lib: &[u16], n: usize, rng: &mut Xoshiro256) -> Vec<u16> {
    let mut pool = lib.to_vec();
    let mut out = vec![n as u16];
    for _ in 0..n {
        let i = rng.below(pool.len() as u32) as usize;
        out.push(pool.swap_remove(i));
    }
    out
}

fn run<J: gx_state::journal::Journal>(n: usize, seed: u64, marked: bool) {
    let (mut g, mut d) = board();
    let lib: Vec<u16> = g.zone_slots(zone::library(0)).to_vec();
    let mut rng = Xoshiro256::from_seed(seed);
    let payload = pick(&lib, n, &mut rng);
    let want = reference(&lib, &payload[1..]);
    let snap = *g;
    let m = marked.then(|| open_mark::<Undo, (), St>(&mut g, &()).unwrap());
    let ev = Event::new(K::LibraryRandomBottom, 1).with_seat(0).with_c(0);
    emit::<J, (), St>(&mut g, &mut d, &mut (), &ev, &payload).unwrap();
    assert_eq!(g.zone_slots(zone::library(0)), &want[..], "n={n}");
    if let Some(m) = m {
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "rollback is byte-equal, n={n}");
    }
}

#[test]
fn the_fold_matches_the_rotation_it_replaced() {
    for (i, n) in [1usize, 2, 3, 17, 60, 149, 150].into_iter().enumerate() {
        run::<NoJournal>(n, 10 + i as u64, false);
    }
}

#[test]
fn a_journalled_fold_rolls_back_byte_equal() {
    for (i, n) in [1usize, 2, 3, 17, 60, 149, 150].into_iter().enumerate() {
        run::<Undo>(n, 30 + i as u64, true);
    }
}

#[test]
fn a_repeated_or_foreign_slot_is_refused() {
    let (mut g, mut d) = board();
    let ev = Event::new(K::LibraryRandomBottom, 1).with_seat(0).with_c(0);
    let before = *g;
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[2, 5, 5]).is_err());
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[1, 999]).is_err());
    assert!(*g == before, "a refused fold changes nothing");
}
