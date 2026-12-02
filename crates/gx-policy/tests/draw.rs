//! `draw`: golden values (computed by an independent implementation of the
//! seeding contract, `golden/seed.tsv` holds more) and its bound.

gx_alloc::install!();

use gx_policy::seed::tag;
use gx_policy::{Ctx, draw};

fn cx(seed: u64, seat: u8, ordinal: u32) -> Ctx {
    Ctx {
        seed,
        seat,
        ordinal,
        turn: 0,
    }
}

#[test]
fn draw_golden_values() {
    let cases: [(Ctx, u64, u32, u32); 5] = [
        (cx(0, 0, 0), 0, 10, 9),
        (cx(7, 1, 1), 1, 100, 66),
        (cx(0xdead_beef_cafe_f00d, 2, 12345), tag::RANDOM, 52, 1),
        (cx(u64::MAX, 3, u32::MAX), 0xabcdef, 1_000_000, 474_167),
        (cx(42, 0, 9), tag::RANDOM, 6, 0),
    ];
    for (c, salt, bound, want) in cases {
        assert_eq!(
            draw(&c, salt, bound),
            want,
            "{c:?} salt {salt:#x} bound {bound}"
        );
    }
}

#[test]
fn draw_is_below_its_bound_and_ignores_the_turn() {
    for bound in [1u32, 2, 3, 7, 10, 1000, u32::MAX] {
        for ordinal in 0..2000u32 {
            for seat in 0..4u8 {
                let c = cx(u64::from(ordinal) * 31, seat, ordinal);
                let d = draw(&c, tag::RANDOM, bound);
                assert!(d < bound, "{d} below {bound}");
                assert_eq!(
                    d,
                    draw(&Ctx { turn: 99, ..c }, tag::RANDOM, bound),
                    "the turn is not an input"
                );
            }
        }
    }
    assert_eq!(draw(&cx(1, 1, 1), tag::RANDOM, 0), 0, "bound 0 gives 0");
}

#[test]
fn draw_is_spread_over_its_bound_and_the_salt_separates_streams() {
    let mut hist = [0u32; 4];
    for ordinal in 0..4000u32 {
        hist[draw(&cx(5, 2, ordinal), tag::RANDOM, 4) as usize] += 1;
    }
    assert!(hist.iter().all(|&n| (800..1200).contains(&n)), "{hist:?}");
    let same = (0..200u32)
        .filter(|&o| {
            draw(&cx(5, 2, o), tag::RANDOM, 1 << 20) == draw(&cx(5, 2, o), tag::TIEBREAK, 1 << 20)
        })
        .count();
    assert!(same < 5, "two salts, two streams ({same} equal)");
}
