//! One life gain per lifelink source in a damage batch (CR 702.15e, 119.9,
//! 510.2).
//!
//! Damage is dealt to each recipient by its own `DamageDealt` row, and each
//! row stages its own `GainLife` for a lifelink source. One source that deals
//! damage to several recipients at once (a double-blocked attacker, divided
//! damage) causes one life gain of the total, not one per recipient: only
//! several sources give separate life gain events (702.15e), and a "whenever
//! you gain life" trigger fires once per event (603.2c).
//!
//! The gain is staged after the run of damage rows that are still ahead of the
//! cursor, not right after its own row, so every damage row of the batch folds
//! its share into it before a replacement of "you gain life" reads it once:
//! "gain that much plus 1" makes a gain of 2 a gain of 3, not two gains of 2
//! made 4 (CR 614.1a, 702.15e).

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
        if r.event_kind() == Some(K::GainLife) {
            if merge_into_earlier(rows, r) {
                continue;
            }
            // After the damage rows no result has been staged for yet.
            let ahead = (at + j + 1..rows.n)
                .take_while(|&i| {
                    rows.ev
                        .get(i)
                        .is_some_and(|e| e.event_kind() == Some(K::DamageDealt))
                })
                .count();
            rows.insert_child(at + j + ahead, *r)?;
            rows.set_applied(at + j + ahead + 1, EMPTY)?;
            continue;
        }
        rows.insert_child(at + j, *r)?;
        rows.set_applied(at + j + 1, EMPTY)?;
        j += 1;
    }
    Ok(())
}

/// Adds lifelink gain `gain`, staged for a damage row, to the gain
/// an earlier row of the same source already staged in this batch, and returns
/// whether it did (so `gain` is not staged). An earlier gain a replacement has
/// touched stays its own event, and `gain` is staged beside it.
pub(super) fn merge_into_earlier(rows: &mut Rows<'_>, gain: &Event) -> bool {
    if gx_state::mutant::on("lifelink-per-recipient") {
        return false;
    }
    let found = (0..rows.n).rev().find(|&i| {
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

/// Whether the gain at `i` is lifelink of damage dealt by `src`, not a gain
/// some effect of the same source staged: the rows just before it are damage
/// rows (and the lifelink gains staged beside them), one of them `src`'s.
fn damage_of_same_source(rows: &Rows<'_>, i: usize, src: u32) -> bool {
    (0..i)
        .rev()
        .filter_map(|j| rows.ev.get(j))
        .take_while(|e| is_damage_result(e))
        .any(|e| e.event_kind() == Some(K::DamageDealt) && e.a == src)
}

/// Takes the lifelink share of the dropped damage row `d` off the gain staged
/// for its source in the damage results from row `from` on, dropping the gain
/// when nothing is left (CR 702.15b: damage not dealt gains no life).
pub(crate) fn unstage_share(rows: &mut Rows<'_>, from: usize, d: &Event) {
    let found = (from..rows.n).find(|&i| {
        let e = rows.ev.get(i).copied().unwrap_or(Event::ZERO);
        e.event_kind() == Some(K::GainLife)
            && e.a == d.a
            && rows.applied_of(i) == EMPTY
            && (from..i).all(|j| rows.ev.get(j).is_some_and(is_damage_result))
    });
    let Some(i) = found else { return };
    let left = rows.ev.get(i).map_or(0, |e| e.b.saturating_sub(d.c()));
    if left == 0 {
        rows.remove(i);
    } else if let Some(e) = rows.ev.get_mut(i) {
        e.b = left;
    }
}

/// Whether `e` is a damage row or a row staged from one (CR 120.3).
fn is_damage_result(e: &Event) -> bool {
    matches!(
        e.event_kind(),
        Some(
            K::DamageDealt
                | K::GainLife
                | K::MarkDamage
                | K::LoseLife
                | K::AddCounters
                | K::RemoveCounters
                | K::LinkSet
        )
    )
}
