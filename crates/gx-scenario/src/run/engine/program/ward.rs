//! The scenario program's ward table (CR 702.21a): every row's ward cost the
//! compact ward code cannot hold, in order of first appearance.
//!
//! Design: [08-triggers.md](../../../../../../docs/hld/08-triggers.md).

use super::Row;
use gx_prog::spell::{GENERIC, Pips};

/// The most entries a ward code can index.
const MAX: usize = 128;

/// Whether the compact ward code holds `p` exactly: generic at most 15 and at
/// most one other lane, with count 1.
fn compact(p: &Pips) -> bool {
    let generic = p.get(GENERIC).copied().unwrap_or(0);
    let mut lanes = p.iter().take(GENERIC).filter(|&&n| n > 0);
    generic <= 15 && lanes.next().is_none_or(|&n| n == 1) && lanes.next().is_none()
}

/// The ward table of `rows`; an error when it would exceed [`MAX`] entries.
pub(super) fn intern(rows: &[Row]) -> Result<Vec<Pips>, String> {
    let mut table: Vec<Pips> = Vec::new();
    for r in rows {
        if !compact(&r.ward) && !table.contains(&r.ward) {
            table.push(r.ward);
        }
    }
    if table.len() > MAX {
        return Err(format!("a scenario has at most {MAX} distinct ward costs"));
    }
    Ok(table)
}
