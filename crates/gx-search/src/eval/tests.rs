//! `net_points`' rounding and its effect on leaf shares, and the `direct` normaliser.

use super::{Normalise, Spec, net_points};
use crate::playout::POT;

/// Weight 64 is a pot worth 64 points: a share of 65,536 scaled by 64 is
/// share / 1,024, rounded symmetrically to the nearest integer.
#[test]
fn net_points_are_per_pot_rounded_nearest() {
    assert_eq!(net_points(64 * 65_536), 64);
    assert_eq!(net_points(64 * 10_000), 10);
    assert_eq!(net_points(64 * 1_023), 1);
    assert_eq!(net_points(64 * 511), 0);
    assert_eq!(net_points(64 * 512), 1);
    assert_eq!(net_points(0), 0);
    assert_eq!(net_points(-1), 0);
    assert_eq!(net_points(-32_767), 0);
    assert_eq!(net_points(-32_768), -1);
    assert_eq!(net_points(32_767), 0);
    assert_eq!(net_points(32_768), 1);
    assert_eq!(net_points(-64 * 65_536), -64);
    assert_eq!(net_points(-64 * 512), -1);
    assert_eq!(net_points(-64 * 511), 0);
    // Small weight (w = 16): a 6% share diff (~3,932) rounds to 1, not 0.
    assert_eq!(net_points(16 * 3_932), 1);
    assert_eq!(net_points(-16 * 3_932), -1);
    for share in [0i64, 1, 511, 512, 1_023, 1_024, 18_951, 65_536] {
        let want = (share + 512) / 1_024;
        assert_eq!(net_points(64 * share), want, "{share}");
        assert_eq!(net_points(-64 * share), -want, "-{share}");
    }
    // Extreme values do not overflow.
    assert_eq!(net_points(i64::MAX), 140_737_488_355_328);
    assert_eq!(net_points(i64::MIN), -140_737_488_355_328);
}

/// With symmetric nearest-integer rounding, a net share lead shifts leaf
/// shares smoothly and monotonically across w = 0, 16, 32, 64, 128.
#[test]
fn net_points_shift_shares_smoothly_across_weights() {
    use crate::sim::leaf;
    let base = [60i64, 60, 60, 60];
    // Seat 0 leads seat 1 by 6.25% of the pot (4,096 / 65,536), giving
    // +1, +2, +4, +8 material points at w = 16, 32, 64, 128.
    let net_shares = [20_480i64, 16_384, 16_384, 12_288];
    let live = 0b1111u8;
    let mut prev_gap = -1i64;
    for w in [0i64, 16, 32, 64, 128] {
        let scores = core::array::from_fn(|i| base[i] + net_points(w * net_shares[i]));
        let vals = leaf::shares(scores, live);
        let gap = vals[0] - vals[1];
        if w == 0 {
            assert_eq!(gap, 0);
        } else {
            assert!(
                gap > prev_gap,
                "w={w}: gap {gap} did not strictly increase over {prev_gap} (scores={scores:?}, vals={vals:?})"
            );
        }
        prev_gap = gap;
    }
}

/// Two positions whose net shares differ by 0.5% of the pot read the same
/// through `shares` at weight 64 (whole points) and differently through
/// `direct`, which hands the net's own shares back.
#[test]
fn direct_separates_what_shares_rounds_away() {
    let live = 0b11u8;
    let read = |n: Normalise, s0: i64, unit: bool| {
        let raw = [64 * s0, 64 * (POT - s0), 0, 0];
        let score = if unit { raw.map(net_points) } else { raw };
        n.value(score, live)
    };
    let (a, b) = (32_800, 33_128);
    assert_eq!(
        read(Normalise::Shares, a, true),
        read(Normalise::Shares, b, true)
    );
    let (da, db) = (
        read(Normalise::Direct, a, false),
        read(Normalise::Direct, b, false),
    );
    assert_ne!(da, db);
    for (d, s0) in [(da, a), (db, b)] {
        assert!(
            (d[0] - s0).abs() <= 1 && (d[1] - (POT - s0)).abs() <= 1,
            "{d:?}"
        );
        assert_eq!((d[2], d[3]), (0, 0));
    }
}

/// A seat that left has 0 and the live seats sum to the pot (to within the
/// floor); no live score gives equal shares; a negative score reads as 0.
#[test]
fn direct_leaves_and_degenerate_scores() {
    let v = Normalise::Direct.value([100, 300, 600, 0], 0b0111);
    assert_eq!(v[3], 0);
    assert!((POT - 3..=POT).contains(&v.iter().sum::<i64>()), "{v:?}");
    assert_eq!(
        Normalise::Direct.value([0, 0, 5, 7], 0b0011),
        [POT / 2, POT / 2, 0, 0]
    );
    assert_eq!(
        Normalise::Direct.value([-5, 10, 0, 0], 0b0011),
        [0, POT, 0, 0]
    );
    assert_eq!(Normalise::of("direct"), Some(Normalise::Direct));
    assert_eq!(Normalise::of("shares"), Some(Normalise::Shares));
    assert_eq!(Normalise::of("x"), None);
}

/// `direct` needs a net signal of positive weight and no material signal
/// at any weight but 0, named in the refusal; the default is unchanged.
#[test]
fn direct_spec_check() {
    let mut s = Spec::DEFAULT;
    s.set_normalise(Normalise::Direct);
    let e = s.check().unwrap_err();
    assert!(e.contains("life"), "{e}");
    s.set_signal_names(&["net:value"]).unwrap();
    s.set_weights(&[0]).unwrap();
    assert!(s.check().unwrap_err().contains("positive"));
    s.set_weights(&[64]).unwrap();
    s.check().unwrap();
    s.set_signal_names(&["life", "net:value"]).unwrap();
    s.set_weights(&[1, 64]).unwrap();
    assert!(s.check().unwrap_err().contains("`life`"));
    s.set_weights(&[0, 64]).unwrap();
    s.check().unwrap();
    assert_ne!(s.resolve().hash(), Spec::DEFAULT.resolve().hash());
    let mut shares = s;
    shares.set_normalise(Normalise::Shares);
    assert_ne!(s.resolve().hash(), shares.resolve().hash());
}
