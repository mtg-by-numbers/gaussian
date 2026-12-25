//! `gx-front::lower::untap_next`: "doesn't untap during its controller's
//! next untap step" (CR 502.3, 611.2a).
//!
//! | `CreateContinuousEffect` | Lowers to |
//! |---|---|
//! | `duration: DuringControllersNextUntapStep`, one change `Rule(UntapStep { Skip, One(ControllerOf(Affected)) })`, source `Source` | `Effect::SkipNextUntap(set)` |
//! | `duration: DuringNextUntapStep(AbilityController)`, one change `Rule(UntapStep { Skip, One(AbilityController) })`, on the source ("your next untap step") | `Effect::SkipYourNextUntap(One(Source))`: the step of the ability's controller, whoever controls the source then (CR 109.5) |
//! | the first over a `Union` of objects ("those creatures") | one `SkipNextUntap` per arm, in one batch (CR 608.2f) |
//!
//! The effect names the object's controller as it resolves (CR 608.2h): that
//! seat's next untap step skips untapping the object, once. Its evaluation is
//! a snapshot or a live effect on the source or targets, which name the same
//! objects (CR 611.2c); a live effect over a set (it also reaches permanents that
//! come under that player's control later) is `Effect::SkipNextUntapLive(set)`,
//! unless its filter only names objects. Any other change keeps the shared
//! lowering's refusal; a second change refuses `shape:untap next changes`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::effects::evaluation;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::rule::Rule;

/// The duration this module lowers.
const NEXT_UNTAP: &str = "DuringControllersNextUntapStep";

/// Whether `a` is `duration: DuringNextUntapStep(AbilityController)` on the
/// source itself (`One(Source)`): the untap step of the ability's controller
/// (CR 109.5, 502.3), who need not control the source then.
fn during_your_next_untap(a: &Value) -> bool {
    let your_step = a
        .get("duration")
        .and_then(|d| d.get("DuringNextUntapStep"))
        .is_some_and(|p| {
            kind(p) == Some("AbilityController") && p.get("args").is_none_or(Value::is_null)
        });
    let on_source = a
        .get("affected")
        .and_then(|x| x.get("Objects"))
        .is_some_and(|o| kind(o) == Some("One") && kind(args(o)) == Some("Source"));
    your_step && on_source
}

/// Whether `c` is `Rule(UntapStep { behavior: Skip, players: One(AbilityController) })`
/// with no unread keys (CR 502.3).
fn skip_your_untap(c: &Value) -> bool {
    if kind(c) != Some("Rule") {
        return false;
    }
    let Some(u) = args(c).get("UntapStep") else {
        return false;
    };
    let Some(fields) = u.obj() else {
        return false;
    };
    let players = u.get("players").unwrap_or(&Value::Null);
    fields.len() == 2
        && u.get("behavior").and_then(Value::str) == Some("Skip")
        && kind(players) == Some("One")
        && kind(args(players)) == Some("AbilityController")
        && args(players).get("args").is_none_or(Value::is_null)
}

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
    a.get("duration").and_then(Value::str) == Some(NEXT_UNTAP) || during_your_next_untap(a)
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

/// Whether `f` passes named objects only ("this creature and that one"): the
/// set is the same however late it is read (CR 611.2c).
fn names_objects(f: &Filter) -> bool {
    match f {
        Filter::SameObject(_) => true,
        Filter::AnyOf(fs) => fs.iter().all(names_objects),
        Filter::AllOf(fs) => fs.iter().any(names_objects),
        _ => false,
    }
}

fn skip_next(a: &Value, set: ObjSet) -> Result<Effect, Refusal> {
    // CR 611.2c: a live effect on one designated object (an arm of "those
    // creatures" too) names the same object a snapshot does; `evaluation`
    // takes both there and refuses a live one on any other set.
    evaluation(a)?;
    let live = a.get("evaluation").and_then(Value::str) == Some("LiveObjects");
    let live = live && matches!(&set, ObjSet::Zone { filter, .. } if !names_objects(filter));
    if kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source") {
        return Err(shape("effect source"));
    }
    let [c] = a.get("changes").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(shape("untap next changes"));
    };
    if during_your_next_untap(a) {
        if set != ObjSet::One(ObjRef::Source) || !skip_your_untap(c) {
            return Err(shape("untap next changes"));
        }
        return Ok(Effect::SkipYourNextUntap(set));
    }
    match super::rule::change(c) {
        Some(Ok(Change::Rule(r))) if *r == Rule::CantUntap => {}
        Some(Err(e)) => return Err(e),
        _ => return Err(shape("untap next changes")),
    }
    Ok(if live {
        Effect::SkipNextUntapLive(set)
    } else {
        Effect::SkipNextUntap(set)
    })
}
