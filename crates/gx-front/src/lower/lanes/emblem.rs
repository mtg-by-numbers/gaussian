//! `gx-front::lower::lanes::emblem`: the M1P-9 lane's emblem lowering: the
//! controller gets an emblem with one ability (CR 114.1, 114.2).
//!
//! `CreateEmblem { abilities: [one], actor: the controller }` lowers to
//! [`Effect::CreateEmblem`] when the one ability is static, triggered or
//! activated, lowered by the shared ability lowering. The emblem is a new
//! object (CR 114.3), so that ability is lowered outside the body that makes
//! it: no trigger event of the maker's, no zone the maker moved to, no
//! "could produce" scope. Its `Source` names the emblem and a target index
//! names the emblem ability's own announcement.
//!
//! Several abilities are one emblem with all of them, [`Effect::CreateEmblemOf`].
//! Another player as the actor (CR 114.1 names the
//! controller), or any other ability kind (a conditional, a replacement, a
//! keyword) refuse `shape:emblem`. What the compiler takes of an emblem is
//! `gx-compile::routine::emblem`'s.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Operation::CreateEmblem"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// One `Operation` by its kind: `CreateEmblem`, else `None`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "CreateEmblem").then(|| emblem(a))
}

/// Whether `v` is the ability's controller as the one player.
fn controller(v: &Value) -> bool {
    kind(v) == Some("One") && kind(args(v)) == Some("AbilityController")
}

/// The one ability of an emblem made by the controller.
fn emblem(a: &Value) -> Result<Effect, Refusal> {
    let abilities = a.get("abilities").and_then(Value::arr).unwrap_or(&[]);
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if abilities.is_empty() || !controller(actor) || !abilities.iter().all(is_one_of) {
        return Err(shape("emblem"));
    }
    // A neutral event resets every trigger-body flag of the maker; no
    // zone the maker moved to carries over.
    let none = TriggerEvent::Step {
        step: Step::Upkeep,
        players: PlayerSet::All,
    };
    let lowered = abilities
        .iter()
        .map(|one| {
            crate::lower::evsubj::body(&none, || {
                crate::lower::atkdef::body(&none, || {
                    crate::lower::dmgtrig::body(&none, || {
                        let _moved = crate::lower::filter::self_moved_to(None);
                        crate::lower::ability::ability(one)
                    })
                })
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Wrong lowerings (scenario mutants): no emblem is made (a draw of none);
    // the emblem's ability does nothing (a static with no change).
    if crate::toggle::on("emblem-none-made") {
        return Ok(Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(0)));
    }
    if crate::toggle::on("emblem-ability-inert") {
        let inert = StaticAbility {
            scope: Scope::This,
            changes: Vec::new(),
            cond: None,
        };
        return Ok(Effect::CreateEmblem(Box::new(Ability::Static(inert))));
    }
    // Wrong lowering (scenario mutant): only the first ability is kept.
    let lowered = if crate::toggle::on("emblem-keeps-first-ability") {
        lowered.into_iter().take(1).collect()
    } else {
        lowered
    };
    // CR 114.1, 114.3: one emblem holds all of the abilities.
    Ok(match <[Ability; 1]>::try_from(lowered) {
        Ok([one]) => Effect::CreateEmblem(Box::new(one)),
        Err(many) => Effect::CreateEmblemOf(many),
    })
}

/// Whether `v` is a static, triggered or activated ability, through any
/// presentation wrapper.
fn is_one_of(v: &Value) -> bool {
    let mut v = v;
    while kind(v) == Some("WithPresentation") {
        v = args(v).get("ability").unwrap_or(&Value::Null);
    }
    matches!(kind(v), Some("Static" | "Triggered" | "Activated"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Value {
        crate::json::parse(s.as_bytes()).expect("json")
    }

    #[test]
    fn another_actor_refuses() {
        let other = parse(
            r#"{"abilities":[{"kind":"Static","args":{}}],
                "actor":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}}"#,
        );
        assert_eq!(effect("CreateEmblem", &other), Some(Err("shape:emblem".into())));
        assert_eq!(effect("Destroy", &other), None);
    }

    #[test]
    fn a_keyword_or_conditional_ability_refuses() {
        for k in ["Keyword", "Conditional", "Replacement"] {
            let v = parse(&format!(
                r#"{{"abilities":[{{"kind":"{k}","args":{{}}}}],
                    "actor":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}"#
            ));
            assert_eq!(effect("CreateEmblem", &v), Some(Err("shape:emblem".into())));
        }
    }
}
