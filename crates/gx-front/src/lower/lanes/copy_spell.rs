//! `gx-front::lower::lanes::copy_spell`: copy a spell or ability on the stack
//! (CR 707.10, 707.10c, 112.2).
//!
//! | `CopyOnStack` | IR |
//! |---|---|
//! | the same, `targets: {"Each": a set}` or `{"To": one object}`, one copy | `Effect::CopySpellTo` (a copy for each member of the set, or one targeting the object; CR 707.10d, 707.10e) |
//! | `object` a target, the source or `EventSubject`, `targets: "May"` or `"Same"`, `times` a constant 1 to 3 or a lowered count expression, one `actor`, no `card`, the `exceptions` that `m1p_copytok::except` reads | `Effect::CopySpell` (`retarget: true` for `"May"`, `false` for `"Same"`) |
//! | the same with one exception `IfPermanentSpell` | `Effect::If` the spell is a permanent spell: the copy with what the exception holds, else a copy with none (CR 707.10f) |
//! | `Retarget`, the ability's controller, a target, the source or the event's spell, `targets: "Must"` or `"May"`, no trigger suppression | `Effect::ChangeTargets` (`CHANGE_TARGETS`; CR 115.7) |
//!
//! A set of copies' targets may leave out "the sole target of that spell"
//! (`ObjRef::EventSpellSoleTarget`, read by `SOLE_TARGET`; CR 115.1, 707.10d).
//!
//! The actor controls the copy and may be any one player (CR 112.2). Every
//! other shape refuses by name: `shape:copy spell` plus `object`, `times`,
//! `targets` (each of them, a specified target), `exceptions`, `card`, `actor`.
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::{number, obj_ref, player_set, set};
use super::{Answer, Hooks, Refusal};
use crate::json::Value;
use crate::lower::{kind, shape};
use gx_ir::effect::{CopySpell, CopySpellTo, CopyTo, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

/// This lane's hooks: the `CopyOnStack` operation.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    obj_ref: Some(sole_target),
    ..Hooks::NONE
};

/// `SoleTargetOf` the trigger's event subject: the only target of the spell the
/// trigger names (CR 115.1, 707.10d); a spell of any other reading is not read.
fn sole_target(v: &Value) -> Answer<ObjRef> {
    (kind(v) == Some("SoleTargetOf")).then(|| match kind(at(v, "args")) {
        Some("EventSubject") => Ok(ObjRef::EventSpellSoleTarget),
        _ => Err(shape("sole target of")),
    })
}

/// The member `k` of `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `Retarget` (CR 115.7): the ability's controller changes the targets of a
/// spell or ability, or chooses new ones: `Effect::ChangeTargets`; with no "may"
/// around it, `Effect::MustChangeTarget` (CR 115.7a, [`optional`]). Any other
/// actor, a `To`/`Random`/player rule for the new target and a trigger
/// suppression refuse by name.
fn retarget(a: &Value) -> Result<Effect, Refusal> {
    if !matches!(at(a, "suppress_triggers"), Value::Null) {
        return Err(shape("retarget suppress"));
    }
    if !matches!(
        player_set(at(a, "actor")),
        Ok(PlayerSet::One(PlayerRef::You))
    ) {
        return Err(shape("retarget actor"));
    }
    let must = match at(a, "targets").str() {
        Some("Must") => true,
        // Any of them, or none (CR 115.7c).
        Some("May" | "AnyNumber") => false,
        _ => return Err(shape("retarget targets")),
    };
    let object = at(a, "object");
    if !must && kind(object) == Some("EventSubject") {
        return Ok(Effect::ChangeTargets(ObjRef::EventSubject));
    }
    match obj_ref(object) {
        Ok(o @ ObjRef::Target(_)) if must => Ok(Effect::MustChangeTarget(o)),
        Ok(o @ (ObjRef::Target(_) | ObjRef::Source)) => Ok(Effect::ChangeTargets(o)),
        _ => Err(shape("retarget object")),
    }
}

/// The steps under a "you may": a player who may change targets or choose new ones may
/// also leave each as it is (CR 115.7d, 608.2d).
pub fn optional(steps: &mut [Effect]) {
    for e in steps {
        if let Effect::MustChangeTarget(o) = e {
            *e = Effect::ChangeTargets(*o);
        }
    }
}

/// Whether a "you may" does nothing but let its player choose new targets: each target can be left as it is (CR 115.7d),
/// so that is the whole choice, and a spell without a target leaves nothing to ask (CR 608.2d).
pub fn only_new_targets(steps: &[Effect]) -> bool {
    // Wrong lowering (scenario mutant): a yes or no is asked first.
    matches!(steps, [Effect::ChangeTargets(_)]) && !crate::toggle::on("new-targets-asked-first")
}

/// One `Operation` by kind: `CopyOnStack` or `Retarget`, else `None`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k == "Retarget" {
        return Some(retarget(a));
    }
    (k == "CopyOnStack").then(|| match permanent_alone(a) {
        Some(said) => copies_by_kind(a, said),
        None => copies(a, at(a, "exceptions")),
    })
}

/// The exceptions of a copy that hold only "if it's a permanent spell", and nothing beside them (CR 707.10f).
fn permanent_alone(a: &Value) -> Option<&Value> {
    let [one] = at(a, "exceptions").arr()? else {
        return None;
    };
    (kind(one) == Some("IfPermanentSpell")).then(|| at(one, "args"))
}

/// A copy with the exceptions `said` when the spell is a permanent spell (CR 110.4b, 707.10f), and else a
/// copy with none: what the spell is is asked as the ability resolves, or as it last was (CR 608.2h).
fn copies_by_kind(a: &Value, said: &Value) -> Result<Effect, Refusal> {
    let then = copies(a, said)?;
    let Effect::CopySpell(c) = &then else {
        return Err(shape("copy spell exceptions"));
    };
    // CR 110.4b: every spell but an instant or a sorcery.
    let but = |t| Filter::Not(Box::new(Filter::Type(t)));
    let kinds = vec![but(CardType::Instant), but(CardType::Sorcery)];
    let permanent = Filter::AllOf(kinds);
    let cond = match c.spell {
        ObjRef::EventSubject => Cond::EventSubjectIs(permanent),
        o => Cond::Is(o, permanent),
    };
    let otherwise = vec![copies(a, &Value::Null)?];
    // Wrong lowering (scenario mutant): the copy of a permanent spell has them no more than another.
    let cond = if crate::toggle::on("permanent-spell-exceptions-lost") {
        Cond::Not(Box::new(cond))
    } else {
        cond
    };
    Ok(Effect::If {
        cond,
        then: vec![then],
        otherwise,
    })
}

/// The copy that a `CopyOnStack` `a` makes, with the exceptions `said`.
fn copies(a: &Value, said: &Value) -> Result<Effect, Refusal> {
    if !matches!(at(a, "card"), Value::Null) {
        return Err(shape("copy spell card"));
    }
    let except = super::m1p_copytok::except(said)?;
    let obj = at(a, "object");
    let spell = if kind(obj) == Some("EventSubject") {
        ObjRef::EventSubject
    } else {
        match obj_ref(obj) {
            Ok(o @ (ObjRef::Target(_) | ObjRef::Source | ObjRef::EventOther)) => o,
            _ => return Err(shape("copy spell object")),
        }
    };
    let times = match number(at(a, "times")) {
        Ok(n @ (Num::Fixed(1..=3) | Num::Expr(_))) => n,
        _ => return Err(shape("copy spell times")),
    };
    let controller = match player_set(at(a, "actor")) {
        Ok(PlayerSet::One(p)) => p,
        _ => return Err(shape("copy spell actor")),
    };
    // CR 707.10d, 707.10e: a copy for each object of a set, or one that
    // targets a named object, takes them without asking; one copy.
    let targets = at(a, "targets");
    let named = match (targets.get("Each"), targets.get("To")) {
        (Some(v), None) => set(v).map(CopyTo::Each).ok(),
        (None, Some(v)) => match set(v) {
            Ok(ObjSet::One(o)) => Some(CopyTo::One(o)),
            _ => None,
        },
        _ => None,
    };
    if targets.get("Each").is_some() || targets.get("To").is_some() {
        let Some(to) = named else {
            return Err(shape("copy spell targets"));
        };
        if !except.is_empty() {
            return Err(shape("copy spell exceptions"));
        }
        if !matches!(times, Num::Fixed(1)) {
            return Err(shape("copy spell times"));
        }
        return Ok(Effect::CopySpellTo(Box::new(CopySpellTo {
            spell,
            controller,
            to,
        })));
    }
    let retarget = match targets.str() {
        Some("May") => true,
        // Scoped wrong lowering (CR 707.10): same-targets copy asks for new targets.
        Some("Same") => crate::toggle::on("copy-same-retargets"),
        _ => return Err(shape("copy spell targets")),
    };
    Ok(Effect::CopySpell(Box::new(CopySpell {
        spell,
        controller,
        times,
        retarget,
        except,
    })))
}
