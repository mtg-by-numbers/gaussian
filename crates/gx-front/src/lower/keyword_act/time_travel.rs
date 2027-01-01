//! `gx-front::lower::keyword_act::time_travel`: "time travel" (CR 701.56a) as one
//! `KeywordAct::TimeTravel`, in a `Repeat` for "time travel three times".
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, Value, field, is_you, number, shape};
use gx_ir::effect::{Effect, KeywordAct};

/// Lowers `KeywordAction::TimeTravel` by `actor`.
pub(super) fn lower(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    crate::lower::statics::check_keys(x, &["times"]).map_err(|_| shape("time travel"))?;
    if !is_you(actor) {
        return Err(shape("time travel actor"));
    }
    let once = vec![Effect::KeywordAct(Box::new(KeywordAct::TimeTravel))];
    Ok(match field(x, "times") {
        Value::Null => once,
        n => vec![Effect::Repeat(number(n)?, once)],
    })
}
