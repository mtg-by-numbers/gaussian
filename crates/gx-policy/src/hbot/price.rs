//! The objects `hbot` pays a cost with, when the cost lets it pay more than it
//! has to ([`SeatView::paying`]).
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | P1 | `DONE` as soon as it is listed | the cost is met, and every further pick only costs | 601.2h, 702.122a |
//! | P2 | creatures tapped for total power: when one is enough alone, the smallest such one | one creature tapped, and the least useful of those that do | 702.122a |
//! | P3 | else the one with the most power | the fewest creatures, and none of them left over: the last pick is never larger than an earlier one, so without that one the total was short | 702.122a |
//! | P4 | between equals, a creature that came this turn, then the lowest listed index | it could not attack anyway | 302.6 |
//! | P5 | `hbot-v3`, any other cost, and what the seat itself discards or sacrifices: a token before a card, then the one worth least, then the lowest listed index | what is given up should be missed least | 601.2h, 701.9a, 701.21a |
//! | P6 | the worth is the trigger order's ([`super::board::worth`]); a land past the ones a seat keeps is worth nothing, any other about a creature; an untapped one and each colour it makes add to it; a commander goes last | a tapped land has given its mana already | 903.3 |
//!
//! P2 needs the power still missing, which the facts name. Without them `hbot`
//! taps the first listed creature, as before. Every other cost names how many objects it takes, so no
//! pick overpays it; up to `hbot`, `heuristic-v0` answers there.

use gx_compile::layout::types::LAND;
use gx_core::control::choose::PickRole;
use gx_core::legal::class;
use gx_encode::view::{Named, Object, Place};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;

use super::board::worth;
use super::cost::LANDS;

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

/// P6: a land the seat needs, between a creature of power 1 and one of power 2.
const LAND_KEPT: i32 = 35;
/// P6: an untapped land over a tapped one, more than all its colours.
const UNTAPPED: i32 = 8;

/// P6: how much the seat would miss `o`: a commander, a card, its worth.
fn missed(v: &SeatView<'_>, p: &Pending<'_>, o: &Object, lands: usize) -> (bool, bool, i32) {
    let worth = if o.types & LAND == 0 {
        worth(v, p, o)
    } else {
        let kept = if lands > usize::from(LANDS) {
            0
        } else {
            LAND_KEPT
        };
        let untapped = o.place == Place::Battlefield && o.status & status::TAPPED == 0;
        let colours = v.facts_of(o, p).map_or(0, |f| f.produces.count_ones());
        kept + if untapped { UNTAPPED } else { 0 } + colours as i32
    };
    (o.commander, o.status & status::TOKEN == 0, worth)
}

/// P5: the listed object the seat misses least, for a pick that gives one up; `None` for any other
/// decision, and for one that may stop here.
pub(super) fn least(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
    if !matches!(v.posing_context(p).role, PickRole::Pay | PickRole::Lose)
        || super::first(p, class::DONE).is_some()
    {
        return None;
    }
    let mut lands = 0;
    v.for_each_priority_obj(|o| {
        let own = o.place == Place::Battlefield && o.controller == 0;
        lands += usize::from(own && o.types & LAND != 0);
    });
    let mut best: Option<((bool, bool, i32), usize)> = None;
    for (i, a) in v.options(p).ok()?.iter().enumerate() {
        let Named::Object(at) = a.subject else {
            continue;
        };
        let rank = missed(v, p, &v.object_at(at)?, lands);
        if best.is_none_or(|(r, _)| rank < r) {
            best = Some((rank, i));
        }
    }
    best.map(|(_, i)| i)
}
