//! `gx-front::lower::lanes::goad`: goad on real cards (CR 701.15a to 701.15d).
//!
//! `Keyword { action: Goad { object }, actor: One(AbilityController) }` lowers
//! to one [`Effect::Continuous`] on that object with [`Rule::Goad`], lasting
//! until the ability's controller's next turn (CR 701.15a, 611.2a, 500.1): the
//! goader is the controller of the ability, and the engine reads it off the
//! effect's record. Any other actor refuses `shape:goad actor`; any other key
//! of the action refuses `shape:goad`.
//!
//! The two requirements a goad is made of, written out ("attacks each combat
//! if able" and "attacks a player other than you if able") in one
//! `CreateContinuousEffect` that lasts until your next turn, lower to the same
//! [`Rule::Goad`] when the second names the ability's controller. Either order;
//! any other pair of changes, another duration or another player keeps its
//! own lowering and refusal.
//!
//! "Is goaded" as a static, a filter that asks whether a creature is goaded,
//! and a goader that is not the ability's controller keep their kind
//! refusals (none of those kinds is in [`KINDS`]).
//!
//! `Keyword`'s sibling `KeywordEach` of `Goad` (an object set, "goad each creature
//! your opponents control") lowers the same way over [`Recipient::Objects`]
//! ([`each`]): the effect fixes the set as it resolves and holds one record for it
//! (CR 611.2c), so a creature that enters later is not goaded. Only a one-object
//! reference or a battlefield set, the controller as the goader and no `until`
//! lower; any other actor, an `until` or another set refuses by shape.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::effects::{check_effect, on, read_as, recipient};
use super::super::filter::{obj_ref, set};
use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjSet, Zone};
use gx_ir::rule::Rule;

/// The parser kinds this lane lowers (the one action; the pair's kinds are in
/// the rule family's list).
pub const KINDS: &[&str] = &["KeywordAction::Goad", "ObjectKeywordAction::Goad"];

/// This lane's hooks: the keyword action and the written-out pair.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// The member `k` of `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is "you": `AbilityController` with no argument.
fn you(v: &Value) -> bool {
    kind(v) == Some("AbilityController") && args(v).is_null()
}

/// The effect that goads `on`, until your next turn (CR 701.15a). Two wrong
/// lowerings, behind toggles for the scenarios' wrong engines: no end, and
/// the attack requirement alone.
fn goaded(on: Recipient) -> Effect {
    let rule = if crate::toggle::on("real-goad-is-must-attack") {
        Rule::MustAttack
    } else {
        Rule::Goad
    };
    let duration = if crate::toggle::on("real-goad-never-ends") {
        Duration::Indefinite
    } else {
        Duration::UntilYourNextTurn
    };
    Effect::Continuous(Continuous {
        duration,
        changes: vec![Change::Rule(Box::new(rule))],
        on,
    })
}

/// One `Operation` by kind and arguments.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match k {
        "Keyword" => keyword(a),
        "CreateContinuousEffect" => pair(a),
        _ => None,
    }
}

/// `Keyword` of `Goad`: the object is goaded until your next turn.
fn keyword(a: &Value) -> Answer<Effect> {
    let x = at(a, "action").get("Goad")?;
    Some((|| {
        let actor = at(a, "actor");
        if kind(actor) != Some("One") || !you(args(actor)) {
            return Err(shape("goad actor"));
        }
        super::super::statics::check_keys(x, &["object"]).map_err(|_| shape("goad"))?;
        let o = obj_ref(at(x, "object"))?;
        Ok(goaded(recipient(ObjSet::One(o))))
    })())
}

/// `Operation::KeywordEach` of `Goad` (CR 701.15a): the objects of the set are
/// goaded until your next turn, by the ability's controller. A multi-target
/// union (`m1_t4`) lowers to one goad per target arm. The caller is
/// `keyword_act::keyword_each`.
pub(crate) fn each(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let x = at(at(a, "action"), "Goad");
    let plain = super::super::statics::check_keys(x, &["until"]).is_ok()
        && matches!(x.get("until"), None | Some(Value::Null));
    if !plain || super::super::statics::check_keys(a, &["action", "actor", "objects"]).is_err() {
        return Err(shape("goad"));
    }
    let actor = at(a, "actor");
    if kind(actor) != Some("One") || !you(args(actor)) {
        return Err(shape("goad actor"));
    }
    let s = set(at(a, "objects"))?;
    match s {
        // Wrong on purpose under a mutant: the set is read as it stands, so a
        // creature that enters later is goaded too (CR 611.2c).
        ObjSet::Zone {
            zone: Zone::Battlefield,
            ..
        } if crate::toggle::on("set-goad-holds-later-creatures") => {
            Ok(vec![goaded(Recipient::Live(s))])
        }
        ObjSet::One(_)
        | ObjSet::Zone {
            zone: Zone::Battlefield,
            ..
        } => Ok(vec![goaded(recipient(s))]),
        ObjSet::Union(arms)
            if arms
                .iter()
                .all(|x| matches!(x, ObjSet::One(gx_ir::filter::ObjRef::Target(_)))) =>
        {
            let mut out: Vec<Effect> = arms.into_iter().map(|arm| goaded(recipient(arm))).collect();
            // Wrong lowering (CR 701.15a): only the first chosen target is goaded.
            if crate::toggle::on("goad-targets-only-first") {
                out.truncate(1);
            }
            Ok(out)
        }
        _ => Err(shape("goad objects")),
    }
}

/// The `RequireCombat` of change `c` with an at-least-one amount, and its
/// attack action's body.
fn require(c: &Value) -> Option<&Value> {
    if kind(c) != Some("Rule") {
        return None;
    }
    let r = args(c).get("RequireCombat")?;
    super::super::statics::check_keys(r, &["action", "amount"]).ok()?;
    let amount = at(r, "amount").get("AtLeast")?;
    if kind(amount) != Some("Constant") || args(amount).int() != Some(1) {
        return None;
    }
    at(r, "action").get("Attack")
}

/// Two changes that together are a goad by you: attack at all, and attack a
/// player other than the ability's controller.
fn goad_pair(cs: &[Value]) -> bool {
    let [x, y] = cs else { return false };
    let (Some(x), Some(y)) = (require(x), require(y)) else {
        return false;
    };
    let any = |v: &Value| v.str() == Some("Any");
    let others = |v: &Value| {
        v.get("Players")
            .is_some_and(|p| kind(p) == Some("OthersThan") && you(args(p)))
    };
    (any(x) && others(y)) || (others(x) && any(y))
}

/// `CreateContinuousEffect` of the pair until your next turn.
fn pair(a: &Value) -> Answer<Effect> {
    let cs = at(a, "changes").arr()?;
    if !goad_pair(cs) {
        return None;
    }
    Some((|| {
        if check_effect(a)? != Duration::UntilYourNextTurn {
            return Err(shape("goad pair duration"));
        }
        let to = read_as(a, on(at(a, "affected"))?);
        Ok(goaded(to))
    })())
}
