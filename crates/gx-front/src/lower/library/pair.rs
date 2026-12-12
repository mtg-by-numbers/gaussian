//! `gx-front::lower::library::pair`: a search for one "up to one" card of each
//! of two to five filters (CR 701.23b, 608.2c), onto [`Library::SearchPair`].
//! Anything else refuses `shape:search choices`.

use super::{count, field};
use crate::json::Value;
use crate::lower::filter::filter;
use crate::lower::{Refusal, empty, shape};
use gx_ir::library::Pair;

/// The most filters of one pair.
const MAX_FILTERS: usize = 5;

/// The `Search` choices `choices` as a pair.
pub(super) fn pair(choices: &[Value]) -> Result<Pair, Refusal> {
    if !(2..=MAX_FILTERS).contains(&choices.len()) {
        return Err(shape("search choices"));
    }
    let mut filters = Vec::with_capacity(choices.len());
    for c in choices {
        if !empty(c.get("constraints")) || count(field(c, "count"))? != (1, false) {
            return Err(shape("search choices"));
        }
        filters.push(filter(field(c, "filter"))?);
    }
    Ok(Pair::OfEach(filters))
}
