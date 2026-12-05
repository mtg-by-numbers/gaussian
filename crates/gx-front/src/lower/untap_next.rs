//! `gx-front::lower::untap_next`: "doesn't untap during its controller's
//! next untap step" (CR 502.3, 611.2a).
//!
//! | `CreateContinuousEffect` | Lowers to |
//! |---|---|
//! | `duration: DuringControllersNextUntapStep`, one change `Rule(UntapStep { Skip, One(ControllerOf(Affected)) })`, source `Source` | `Effect::SkipNextUntap(set)` |
//! | the same over a `Union` of objects ("those creatures") | one `SkipNextUntap` per arm, in one batch (CR 608.2f) |
//!
//! The effect names the object's controller as it resolves (CR 608.2h): that
//! seat's next untap step skips untapping the object, once. Its evaluation is
//! a snapshot or a live effect on the source or targets, which name the same
//! objects (CR 611.2c); a live effect over a set (it would also reach permanents that
//! come under that player's control later) keeps the
//! `EffectEvaluation::LiveObjects` refusal. Any other change keeps the shared
//! lowering's refusal; a second change refuses `shape:untap next changes`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::effects::evaluation;
use super::{Refusal, kind, shape};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::rule::Rule;

/// The duration this module lowers.
const NEXT_UNTAP: &str = "DuringControllersNextUntapStep";

/// A `CreateContinuousEffect` lasting until its object's controller's next
/// untap step; `None` for any other operation or duration.
pub fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    (k == "CreateContinuousEffect" && lasts_to_next_untap(a)).then(|| {
        let set = super::filter::set(objects(a)?)?;
        skip_next(a, set)
    })
}

/// Whether a `CreateContinuousEffect`'s arguments last until the next untap
/// step (`ability::unions` asks before it expands a union of objects).
pub fn lasts_to_next_untap(a: &Value) -> bool {
    a.get("duration").and_then(Value::str) == Some(NEXT_UNTAP)
}

/// A union of objects ("those creatures": each target of a slot): one effect
/// per arm, which `ability::unions` runs as one batch (CR 608.2f).
pub fn effects_of(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let mut sets = Vec::new();
    super::filter::set_list(objects(a)?, &mut sets)?;
    sets.into_iter().map(|s| skip_next(a, s)).collect()
}

/// The `EffectSubjects::Objects` set.
fn objects(a: &Value) -> Result<&Value, Refusal> {
    a.get("affected")
        .and_then(|x| x.get("Objects"))
        .ok_or_else(|| shape("untap next objects"))
}

fn skip_next(a: &Value, set: ObjSet) -> Result<Effect, Refusal> {
    // CR 611.2c: a live effect on one designated object (an arm of "those
    // creatures" too) names the same object a snapshot does.
    if !matches!(set, ObjSet::One(ObjRef::Source | ObjRef::Target(_))) {
        evaluation(a)?;
    }
    if kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source") {
        return Err(shape("effect source"));
    }
    let [c] = a.get("changes").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(shape("untap next changes"));
    };
    match super::rule::change(c) {
        Some(Ok(Change::Rule(r))) if *r == Rule::CantUntap => {}
        Some(Err(e)) => return Err(e),
        _ => return Err(shape("untap next changes")),
    }
    Ok(Effect::SkipNextUntap(set))
}
