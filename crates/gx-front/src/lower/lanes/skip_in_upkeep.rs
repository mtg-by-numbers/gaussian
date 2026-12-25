//! `gx-front::lower::lanes::skip_in_upkeep`: a skipped draw step in an upkeep trigger
//! (CR 500.11, 614.10).
//!
//! The parser's record of a skip names the step and not the turn: a skip of this turn's draw step
//! and a skip of the next draw step are both `Skip { part: DrawStep }`. `keyword_act::skip`
//! lowers the record to the next step. In an upkeep trigger the draw step of the same turn is
//! still to come, and the two part: a second skip of this turn's step finds nothing left to
//! skip, while a second skip of the next step waits for the turn after (CR 614.10a). Such an
//! ability refuses (`shape:draw step skip in an upkeep`) until the record says which one is meant.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::shape;
use gx_ir::ability::Ability;

/// This lane lowers no kind of its own; it only refuses.
pub const KINDS: &[&str] = &[];

/// This lane's hook: asked before the shared lowering of a triggered ability.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    ..Hooks::NONE
};

/// Whether some instruction in `v` skips a draw step.
fn skips_draw(v: &Value) -> bool {
    let here = v.get("Skip").and_then(|s| s.get("part")).and_then(Value::str);
    here == Some("DrawStep")
        || match v {
            Value::Obj(kv) => kv.iter().any(|(_, x)| skips_draw(x)),
            Value::Arr(xs) => xs.iter().any(skips_draw),
            _ => false,
        }
}

/// The refusal of an upkeep trigger that skips a draw step; `None` for every other ability.
fn triggered(a: &Value, ev: &Value) -> Answer<Ability> {
    let point = ev.get("Turn").and_then(|t| t.get("point")).and_then(Value::str);
    (point == Some("UpkeepBegins") && skips_draw(a))
        .then(|| Err(shape("draw step skip in an upkeep")))
}
