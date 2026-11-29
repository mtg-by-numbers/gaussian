//! Random results: xoshiro256**, the `ChanceSource`s, the tape encoding and
//! replay with no seed (docs/hld/03-events-journal.md "Randomness", "Algorithms";
//! docs/hld/12-state-blob.md "Random results"; CR 701.24a, 705.1, 706.1).

gx_alloc::install!();

use gx_state::event::{Purpose, SourceFlag};
use gx_state::rng::{
    Ask, ChanceError, ChanceSource, MAX_SHUFFLE, Picker, Recorder, Recording, Rng, Search, Tape,
    Xoshiro256, flip_coin, is_permutation, permute, roll_die,
};

/// Three outputs from state (1, 2, 3, 4), worked by hand from the algorithm's
/// description: rotl(s1 * 5, 7) * 9, then the xor-shift-rotate step.
#[test]
fn xoshiro_matches_hand_worked_outputs() {
    let armed = gx_alloc::check::arm();
    let mut g = Xoshiro256::from_words([1, 2, 3, 4]).unwrap();
    assert_eq!(g.next_u64(), 11_520);
    assert_eq!(g.next_u64(), 0);
    assert_eq!(g.next_u64(), 1_509_978_240);
    assert_eq!(armed.disarm(), 0);
}

/// The state converts to and from the header's 32 bytes (01-header `rng`);
/// the all-zero state is refused, and a seeded state is never zero.
#[test]
fn state_round_trips_through_header_bytes() {
    let armed = gx_alloc::check::arm();
    let mut g = Xoshiro256::from_seed(0x5eed);
    for _ in 0..5 {
        g.next_u64();
    }
    let bytes = g.to_bytes();
    assert_eq!(bytes.len(), Xoshiro256::BYTES);
    let mut h = Xoshiro256::from_bytes(&bytes).unwrap();
    assert_eq!(h, g);
    for _ in 0..100 {
        assert_eq!(h.next_u64(), g.next_u64());
    }
    assert_eq!(Xoshiro256::from_bytes(&[0; 32]), None);
    assert_eq!(Xoshiro256::from_words([0; 4]), None);
    assert_ne!(Xoshiro256::from_seed(0).to_bytes(), [0; 32]);
    let one = Xoshiro256::from_words([1, 0, 0, 0]).unwrap().to_bytes();
    assert_eq!(one[0], 1);
    assert!(one[1..].iter().all(|&b| b == 0));
    assert_eq!(armed.disarm(), 0);
}

/// `below` stays in range for awkward bounds and reaches every value of a small one.
#[test]
fn below_is_in_range_and_covers_small_bounds() {
    let armed = gx_alloc::check::arm();
    let mut g = Xoshiro256::from_seed(7);
    for bound in [1u32, 2, 3, 6, 7, 20, 1000, u32::MAX, (1 << 31) + 1] {
        for _ in 0..200 {
            assert!(g.below(bound) < bound);
        }
    }
    let mut seen = [0u32; 6];
    for _ in 0..600 {
        seen[g.below(6) as usize] += 1;
    }
    assert!(seen.iter().all(|&n| n > 50), "{seen:?}");
    assert_eq!(armed.disarm(), 0);
}

const LIB: usize = 40;

/// A fixed script of draws: shuffles, coin flips and die rolls, returning every result.
fn script<S: ChanceSource>(
    src: &mut S,
    out: &mut [u32; 6],
    orders: &mut [[u16; LIB]; 2],
) -> Result<(), ChanceError> {
    src.shuffle(&mut orders[0])?;
    out[0] = flip_coin(src)? as u32;
    out[1] = roll_die(src, 6)?;
    out[2] = roll_die(src, 20)?;
    src.shuffle(&mut orders[1][..LIB - 3])?;
    out[3] = flip_coin(src)? as u32;
    out[4] = src.chance(Purpose::Pick, 3)?;
    out[5] = roll_die(src, 6)?;
    Ok(())
}

/// Shuffles, coin flips and die rolls drawn live from `Rng` replay identically
/// from a `Tape` of their recorded results, with no seed (CR 701.24a, 705.1, 706.1;
/// 03 "Randomness"; 12 "Random results").
#[test]
fn rng_draws_replay_from_tape_without_seed() {
    let armed = gx_alloc::check::arm();
    let mut words = [0u32; 256];
    let (mut live, mut live_orders) = ([0u32; 6], [[0u16; LIB]; 2]);
    let used = {
        let mut rec = Recording {
            inner: Rng::new(Xoshiro256::from_seed(2026)),
            rec: Recorder::new(&mut words),
        };
        script(&mut rec, &mut live, &mut live_orders).unwrap();
        rec.rec.words().len()
    };
    assert_eq!(used, 2 * (2 + LIB) - 3 + 6 * 3);
    assert!(is_permutation(&live_orders[0]));
    assert!(is_permutation(&live_orders[1][..LIB - 3]));
    assert!(live[1] >= 1 && live[1] <= 6 && live[2] >= 1 && live[2] <= 20);

    // Replay: no seed anywhere, only the recorded results.
    let mut tape = Tape::new(&words[..used]);
    let (mut again, mut again_orders) = ([0u32; 6], [[0u16; LIB]; 2]);
    script(&mut tape, &mut again, &mut again_orders).unwrap();
    assert_eq!(again, live);
    assert_eq!(again_orders, live_orders);
    assert!(tape.is_done());
    assert_eq!(tape.draws(), 8);
    assert_eq!(<Tape as ChanceSource>::FLAG, SourceFlag::Tape);
    assert_eq!(<Rng as ChanceSource>::FLAG, SourceFlag::Rng);
    assert_eq!(armed.disarm(), 0);
}

/// A tape replays across a generator change: results from one seed replay the
/// same, and differ from another seed's live draws (03 "Randomness").
#[test]
fn tape_does_not_depend_on_the_generator() {
    let armed = gx_alloc::check::arm();
    let mut words = [0u32; 256];
    let (mut a, mut ao) = ([0u32; 6], [[0u16; LIB]; 2]);
    let n = {
        let mut rec = Recording {
            inner: Rng::new(Xoshiro256::from_seed(1)),
            rec: Recorder::new(&mut words),
        };
        script(&mut rec, &mut a, &mut ao).unwrap();
        rec.rec.words().len()
    };
    let (mut b, mut bo) = ([0u32; 6], [[0u16; LIB]; 2]);
    script(&mut Rng::new(Xoshiro256::from_seed(2)), &mut b, &mut bo).unwrap();
    assert_ne!(ao, bo);
    let (mut c, mut co) = ([0u32; 6], [[0u16; LIB]; 2]);
    script(&mut Tape::new(&words[..n]), &mut c, &mut co).unwrap();
    assert_eq!((c, co), (a, ao));
    assert_eq!(armed.disarm(), 0);
}

/// A tape record for another purpose or bound is a divergence; a short tape is
/// exhausted; a value out of range is refused (03 "Failure modes", 12).
#[test]
fn tape_mismatch_is_a_divergence() {
    let armed = gx_alloc::check::arm();
    let mut words = [0u32; 16];
    let n = {
        let mut r = Recorder::new(&mut words);
        r.chance(Purpose::Coin, 2, 1).unwrap();
        r.words().len()
    };
    let w = &words[..n];
    assert_eq!(
        Tape::new(w).chance(Purpose::Die, 2),
        Err(ChanceError::Divergence {
            draw: 0,
            expected: Ask::chance(Purpose::Die, 2),
            got: Ask::chance(Purpose::Coin, 2)
        })
    );
    assert!(matches!(
        Tape::new(w).chance(Purpose::Coin, 6),
        Err(ChanceError::Divergence { .. })
    ));
    assert!(matches!(
        Tape::new(w).shuffle(&mut [0u16; 2]),
        Err(ChanceError::Divergence { .. })
    ));
    let mut t = Tape::new(w);
    assert_eq!(flip_coin(&mut t), Ok(false));
    assert_eq!(
        t.chance(Purpose::Coin, 2),
        Err(ChanceError::Exhausted {
            draw: 1,
            expected: Ask::chance(Purpose::Coin, 2)
        })
    );
    let bad = [57u32, 2, 2];
    assert_eq!(
        Tape::new(&bad).chance(Purpose::Coin, 2),
        Err(ChanceError::BadResult { draw: 0 })
    );
    let dup = [2u32, 3, 0, 0, 1];
    assert_eq!(
        Tape::new(&dup).shuffle(&mut [0u16; 3]),
        Err(ChanceError::BadResult { draw: 0 })
    );
    assert!(matches!(
        Rng::new(Xoshiro256::from_seed(1)).chance(Purpose::Die, 0),
        Err(ChanceError::BadAsk(_))
    ));
    let mut big = [0u16; MAX_SHUFFLE + 1];
    assert!(matches!(
        Rng::new(Xoshiro256::from_seed(1)).shuffle(&mut big),
        Err(ChanceError::BadAsk(_))
    ));
    assert_eq!(armed.disarm(), 0);
}

/// The shuffle's order is the random result: applying it moves the item at
/// `order[k]` to `k`, and a non-permutation changes nothing (CR 701.24a, D20).
#[test]
fn shuffle_applies_the_recorded_order() {
    let armed = gx_alloc::check::arm();
    let mut cards = [10u32, 11, 12, 13, 14];
    let order = [3u16, 0, 4, 1, 2];
    assert!(permute(&mut cards, &order));
    assert_eq!(cards, [13, 10, 14, 11, 12]);

    let mut lib = [0u32; LIB];
    for (i, c) in lib.iter_mut().enumerate() {
        *c = 100 + i as u32;
    }
    let before = lib;
    let mut o = [0u16; LIB];
    Rng::new(Xoshiro256::from_seed(99)).shuffle(&mut o).unwrap();
    assert!(permute(&mut lib, &o));
    for k in 0..LIB {
        assert_eq!(lib[k], before[o[k] as usize]);
    }
    let mut same = before;
    assert!(!permute(&mut same, &[0u16; LIB]));
    assert!(!permute(&mut same, &o[..3]));
    assert_eq!(same, before);
    assert_eq!(armed.disarm(), 0);
}

struct Fixed(u32);
impl Picker for Fixed {
    fn pick(&mut self, _p: Purpose, _bound: u32) -> u32 {
        self.0
    }
}

/// `Search` takes results from a picker, refuses an out-of-range pick, and its
/// default order is a permutation (03 "Randomness": `gx-search` picks).
#[test]
fn search_takes_picks_and_refuses_bad_ones() {
    let armed = gx_alloc::check::arm();
    let mut s = Search::new(Fixed(0));
    assert_eq!(roll_die(&mut s, 6), Ok(1));
    let mut o = [0u16; 8];
    s.shuffle(&mut o).unwrap();
    assert!(is_permutation(&o));
    assert_eq!(<Search<Fixed> as ChanceSource>::FLAG, SourceFlag::Search);
    let mut bad = Search::new(Fixed(9));
    assert_eq!(
        bad.chance(Purpose::Coin, 2),
        Err(ChanceError::BadResult { draw: 0 })
    );
    assert_eq!(
        bad.shuffle(&mut [0u16; 4]),
        Err(ChanceError::BadResult { draw: 0 })
    );
    assert_eq!(armed.disarm(), 0);
}

/// A full recorder reports `TapeFull` and writes no partial record.
#[test]
fn recorder_overflow_is_reported() {
    let armed = gx_alloc::check::arm();
    let mut words = [0u32; 4];
    let mut r = Recorder::new(&mut words);
    r.chance(Purpose::Coin, 2, 0).unwrap();
    assert_eq!(r.chance(Purpose::Coin, 2, 0), Err(ChanceError::TapeFull));
    assert_eq!(r.shuffle(&[0, 1]), Err(ChanceError::TapeFull));
    assert_eq!(r.words().len(), 3);
    assert_eq!(armed.disarm(), 0);
}
