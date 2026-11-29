//! Review fixes in cost totals (F18): a `{C}` reduction reduces only `{C}`
//! pips and never spills into generic (CR 118.7d); a coloured one past its
//! pips does (118.7c). Armed: zero allocations.

gx_alloc::install!();

use gx_core::cost::total;

/// `{C}{2}` reduced by `{C}{C}` is `{2}`: the surplus `{C}` is lost.
#[test]
fn a_colourless_reduction_never_reduces_generic() {
    let armed = gx_alloc::check::arm();
    let base = [0, 0, 0, 0, 0, 1, 0, 2];
    let cc = [0, 0, 0, 0, 0, 2, 0, 0];
    assert_eq!(total(&base, &[], &[0; 8], &cc), [0, 0, 0, 0, 0, 0, 0, 2]);
    let rr = [0, 0, 0, 2, 0, 0, 0, 0];
    let red = [0, 0, 0, 1, 0, 0, 0, 2];
    assert_eq!(total(&red, &[], &[0; 8], &rr), [0, 0, 0, 0, 0, 0, 0, 1]);
    assert_eq!(armed.disarm(), 0);
}
