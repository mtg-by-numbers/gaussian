//! One life gain per lifelink source in a damage batch (CR 702.15e, 119.9,
//! 510.2).
//!
//! Damage is dealt to each recipient by its own `DamageDealt` row, and each
//! row stages its own `GainLife` for a lifelink source. One source that deals
//! damage to several recipients at once (a double-blocked attacker, divided
//! damage) causes one life gain of the total, not one per recipient: only
//! several sources give separate life gain events (702.15e), and a "whenever
//! you gain life" trigger fires once per event (603.2c).

use super::{ReplError, Rows};
use gx_state::event::{Event, EventKind as K};
use gx_view::repl_index::EMPTY;

/// Stages `results` of the final damage row `at` as its children, each with
/// an empty applied set; a lifelink gain joins the earlier row of its source
/// ([`merge_into_earlier`]) instead.
pub(super) fn stage_results(
    rows: &mut Rows<'_>,
    at: usize,
    results: &[Event],
) -> Result<(), ReplError> {
    let mut j = 0;
    for r in results {
        if r.event_kind() == Some(K::GainLife) && merge_into_earlier(rows, at, r) {
            continue;
        }
        rows.insert_child(at + j, *r)?;
        rows.set_applied(at + j + 1, EMPTY)?;
        j += 1;
    }
    Ok(())
}

/// Adds lifelink gain `gain`, staged for the damage row at `at`, to the gain
/// an earlier row of the same source already staged in this batch, and returns
/// whether it did (so `gain` is not staged). An earlier gain a replacement has
/// touched stays its own event, and `gain` is staged beside it.
pub(super) fn merge_into_earlier(rows: &mut Rows<'_>, at: usize, gain: &Event) -> bool {
    if gx_state::mutant::on("lifelink-per-recipient") {
        return false;
    }
    let found = (0..at).rev().find(|&i| {
        let e = rows.ev.get(i).copied().unwrap_or(Event::ZERO);
        e.event_kind() == Some(K::GainLife)
            && e.a == gain.a
            && e.seat() == gain.seat()
            && rows.applied_of(i) == EMPTY
            && damage_of_same_source(rows, i, gain.a)
    });
    let Some(e) = found.and_then(|i| rows.ev.get_mut(i)) else {
        return false;
    };
    e.b = e.b.saturating_add(gain.b);
    true
}

/// Whether the nearest `DamageDealt` row before `i` is dealt by `src`: the
/// gain at `i` is that damage's lifelink, not a gain some effect of the same
/// source staged.
fn damage_of_same_source(rows: &Rows<'_>, i: usize, src: u32) -> bool {
    (0..i)
        .rev()
        .filter_map(|j| rows.ev.get(j))
        .find(|e| e.event_kind() == Some(K::DamageDealt))
        .is_some_and(|e| e.a == src)
}
