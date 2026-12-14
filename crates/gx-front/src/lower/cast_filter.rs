//! `gx-front::lower::cast_filter`: the `Cast` object filter inside a spell filter: "spells you cast
//! from your graveyard" (CR 601.2a, 601.2f).
//!
//! The filter says where the spell was cast from, so it lowers to [`Filter::CastFrom`] (the
//! zone), and for a hand or graveyard of "your" an owner test beside it (a card in a hand or
//! a graveyard is its owner's, CR 404.1, 108.3). `by` is absent or the ability's controller, as
//! for the source's own test (`super::flow::cast_from`); no zone is refused by name
//! (`shape:cast filter without a zone`), since "was cast" holds of every spell a cost is set
//! for and of none elsewhere. Compile accepts the atom only at a cost modifier's spell filter.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::filter::{Filter, Relation};

/// The filter of a `Cast` object filter whose arguments are `a`.
pub fn filter(a: &Value) -> Result<Filter, Refusal> {
    let zone = super::flow::cast_from_of(a)?.ok_or_else(|| shape("cast filter without a zone"))?;
    let from = a.get("from").unwrap_or(&Value::Null);
    let mine = from
        .get("Players")
        .and_then(|p| p.get("players"))
        .is_some_and(|w| kind(w) == Some("One") && kind(args(w)) == Some("AbilityController"));
    let at = Filter::CastFrom(zone);
    Ok(if mine {
        Filter::AllOf(vec![at, Filter::Owner(Relation::You)])
    } else {
        at
    })
}
