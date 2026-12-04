//! `gx-front::lower::act_mods`: an activated ability's "this ability costs
//! {1} less to activate for each <filter>" modifier (CR 601.2f, 118.7) onto
//! [`gx_ir::cost::CostPart::ReduceGenericEach`].
//!
//! The release writes it in `limits.modifiers`: one `ActivationRule` with a
//! `Cost` whose `condition` is null and whose `Reduce` has one reduction, no
//! colour and `spill_into_generic`, counting a shared-battlefield zone of
//! permanents. The counted filter must name the ability controller (the
//! engine leg adds exactly that controller), and after dropping that leaf it
//! may hold only a card type, a subtype or a fixed power test. The
//! per-object amount is 1: the `Multiply` shape never appears in a release
//! reduction, so it refuses. A conditional reduction, two reductions, a
//! coloured reduction or any other modifier refuses.

use super::filter::{filter as object_filter, scope};
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::cost::CostPart;
use gx_ir::filter::{Filter, Relation, Zone};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The reduction `mods` (a `limits.modifiers` value) writes, or `None` when
/// there are no modifiers; anything else refuses.
pub fn reduce(mods: &Value) -> Result<Option<CostPart>, Refusal> {
    let Some(list) = mods.arr() else {
        return Ok(None);
    };
    if list.is_empty() {
        return Ok(None);
    }
    let [m] = list else {
        return Err(shape("activation cost modifier"));
    };
    if kind(m) != Some("ActivationRule") {
        return Err(shape("activation cost modifier"));
    }
    let cost = field(args(m), "Cost");
    if !null(cost.get("condition")) {
        return Err(shape("conditional activation reduction"));
    }
    let ra = field(cost, "modifier").get("Reduce").ok_or_else(refused)?;
    if ra.get("spill_into_generic") != Some(&Value::Bool(true)) {
        return Err(shape("activation cost modifier"));
    }
    let [red] = ra
        .get("reductions")
        .and_then(Value::arr)
        .ok_or_else(refused)?
    else {
        return Err(shape("activation cost modifier"));
    };
    if !null(red.get("color")) {
        return Err(shape("activation cost modifier"));
    }
    Ok(Some(CostPart::ReduceGenericEach {
        per: 1,
        filter: counted(field(red, "amount"))?,
    }))
}

fn refused() -> Refusal {
    shape("activation cost modifier")
}

/// The counted filter from a `CountObjects(Zone{.., Permanent, Shared
/// Battlefield})` amount.
fn counted(amount: &Value) -> Result<Filter, Refusal> {
    if kind(amount) != Some("CountObjects") {
        return Err(refused());
    }
    let set = args(amount);
    if kind(set) != Some("Zone") {
        return Err(refused());
    }
    let za = args(set);
    if kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(refused());
    }
    let f = object_filter(field(za, "filter"))?;
    if !has_controller(&f) {
        return Err(refused());
    }
    super::act_cond::counted(f)
}

/// Whether the filter names the ability controller at the top level (the
/// engine leg counts the activator's permanents, so the leaf is the leg's).
fn has_controller(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(has_controller),
        _ => false,
    }
}
