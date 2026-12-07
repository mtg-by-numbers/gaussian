//! `net_points`' rounding and its effect on leaf shares.

use super::net_points;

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
