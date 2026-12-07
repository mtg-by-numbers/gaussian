//! `gx-encode::kit::row_refs`: every row reference of an encode is -1 or a counted
//! row of the block its column names.
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("Schema and
//! hash", "Conformance kit"); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::format;
use std::string::String;

use crate::schema::{Block, RowRef, Schema};

/// Checks one encode's row references: `rows` is each state block's count, `cells`
/// the state output, `options` the option rows written (whole rows). A
/// [`RowRef::To`] cell, and a [`RowRef::By`] cell whose kind cell selects an
/// arm, must be -1 or below the target block's count. Names the block, row
/// and column of the first cell that is not.
pub fn check_row_refs(
    s: &Schema,
    rows: &[u16],
    cells: &[i32],
    options: &[i32],
) -> Result<(), String> {
    let count = |name: &str| {
        s.block(name)
            .and_then(|i| rows.get(i))
            .map_or(0, |&n| i32::from(n))
    };
    let block = |b: &Block, data: &[i32], n: usize| -> Result<(), String> {
        for (r, row) in data.chunks_exact(b.width()).take(n).enumerate() {
            for (c, col) in b.cols.iter().enumerate() {
                let kind = match col.to {
                    RowRef::By { by, .. } => b
                        .cols
                        .iter()
                        .position(|d| d.name == by)
                        .and_then(|k| row.get(k))
                        .map_or(0, |&k| k),
                    _ => 0,
                };
                let Some(to) = col.to.target(kind) else {
                    continue;
                };
                let v = row.get(c).copied().unwrap_or(-1);
                if v != -1 && !(0..count(to)).contains(&v) {
                    return Err(format!(
                        "{} row {r} column {}: {v} is neither -1 nor one of the {} rows of {to}",
                        b.name,
                        col.name,
                        count(to)
                    ));
                }
            }
        }
        Ok(())
    };
    for (i, b) in s.blocks.iter().enumerate() {
        let at = s.offset(i);
        let n = rows.get(i).map_or(0, |&n| usize::from(n));
        block(b, cells.get(at..at + b.cells()).unwrap_or_default(), n)?;
    }
    let w = s.options.width();
    block(&s.options, options, options.len() / w.max(1))
}
