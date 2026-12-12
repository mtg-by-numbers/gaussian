//! The objects `hbot` pays a cost with, when the cost lets it pay more than it
//! has to ([`SeatView::paying`]).
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | P1 | `DONE` as soon as it is listed | the cost is met, and every further pick only costs | 601.2h, 702.122a |
//! | P2 | creatures tapped for total power: when one is enough alone, the smallest such one | one creature tapped, and the least useful of those that do | 702.122a |
//! | P3 | else the one with the most power | the fewest creatures, and none of them left over: the last pick is never larger than an earlier one, so without that one the total was short | 702.122a |
//! | P4 | between equals, a creature that came this turn, then the lowest listed index | it could not attack anyway | 302.6 |
//!
//! P2 needs the power still missing, which the facts name. Without them the first
//! listed creature is tapped, as before. Every other cost names how many objects it takes, so no
//! pick overpays it, and `heuristic-v0` answers.

use gx_core::legal::class;
use gx_encode::view::Named;
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;

/// The answer to a decision that pays a cost; `None` when the decision pays
/// none, or which object pays is all it asks.
pub(super) fn choose(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
    let paying = v.paying(p)?;
    if let Some(done) = super::first(p, class::DONE) {
        return Some(done);
    }
    let short = paying.power?;
    let mut best: Option<((bool, i32, bool), usize)> = None;
    for (i, a) in v.options(p).ok()?.iter().enumerate() {
        let Named::Object(at) = a.subject else {
            continue;
        };
        let o = v.object_at(at)?;
        let power = i32::from(o.power);
        let alone = power >= short;
        let rank = (
            alone,
            if alone { -power } else { power },
            o.status & status::SICK != 0,
        );
        if best.is_none_or(|(r, _)| rank > r) {
            best = Some((rank, i));
        }
    }
    best.map(|(_, i)| i)
}
