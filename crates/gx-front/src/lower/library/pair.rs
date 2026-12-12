//! `gx-front::lower::library::pair`: a search for one "up to one" card of each
//! of two to five filters (CR 701.23b, 608.2c), onto [`Library::SearchPair`].
//! Anything else refuses `shape:search choices`.

use super::{count, field};
use crate::json::Value;
use crate::lower::filter::filter;
use crate::lower::{Refusal, empty, shape};
use gx_ir::filter::{CardType, Filter, Supertype};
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

/// The one choice `c` of up to two basic land cards that share a land type
/// (CR 205.3i, 305.6, 701.23b) as a pair; any other choice with a constraint
/// keeps `shape:search constraint`.
pub(super) fn shared_land_type(c: &Value) -> Result<Pair, Refusal> {
    let refused = || shape("search constraint");
    let shared = c.get("constraints").and_then(Value::arr).is_some_and(
        |k| matches!(k, [x] if x.get("CommonProperty").and_then(Value::str) == Some("LandTypes")),
    );
    if !shared {
        return Err(refused());
    }
    let f = filter(field(c, "filter"))?;
    let basic_land = matches!(&f, Filter::AllOf(v) if matches!(v.as_slice(),
        [Filter::Supertype(Supertype::Basic), Filter::Type(CardType::Land)]));
    if !basic_land || count(field(c, "count"))? != (2, false) {
        return Err(refused());
    }
    Ok(Pair::SharedLandType { filter: f, max: 2 })
}
