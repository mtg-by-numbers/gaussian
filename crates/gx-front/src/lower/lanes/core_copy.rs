//! `gx-front::lower::lanes::core_copy`: the CORE-4 lane's lowering for
//! `Change::CopyOf` (CR 707.2, 613.1a, 613.2a).
//!
//! A resolving effect whose one change is "the affected objects become a copy
//! of that object" lowers here, through the shared continuous-effect helpers:
//! the change is `Change::CopyOf(object)`, and the engine's layer-1a part
//! applies the values `gx-compile::layout::copy` has it read as the effect is
//! made. The lane answers only that exact shape: a `CopyOf` alone in its
//! effect. Its exceptions are read where a token copy's are (`m1p_copytok::except`), and every other shape — two
//! changes, another duration or evaluation, players as the subject — returns
//! `None`, which keeps the shared lowering and its refusal.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Effect;

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(copy_effect),
    ..Hooks::NONE
};

/// `CreateContinuousEffect` of one `CopyOf` change, with the exceptions a token copy may have: the
/// shared effect helpers, with the copy change's object as the copy source.
fn copy_effect(k: &str, a: &Value) -> Answer<Effect> {
    use super::super::{args, effects, filter, kind};
    if k != "CreateContinuousEffect" {
        return None;
    }
    let [c] = a.get("changes")?.arr()? else {
        return None;
    };
    if kind(c) != Some("CopyOf") {
        return None;
    }
    let ca = args(c);
    let object = ca.get("object")?;
    let affected = a.get("affected")?;
    Some((|| {
        let duration = match effects::check_effect(a)? {
            d @ (gx_ir::continuous::Duration::EndOfTurn
            | gx_ir::continuous::Duration::UntilYourNextTurn
            | gx_ir::continuous::Duration::UntilNextEndStep
            | gx_ir::continuous::Duration::Indefinite) => d,
            gx_ir::continuous::Duration::WhileSourcePhasedIn => {
                return Err("Duration::WhileOnBattlefield".into());
            }
            gx_ir::continuous::Duration::WhileSourceOnBattlefield => {
                return Err("Duration::UntilEvent".into());
            }
            gx_ir::continuous::Duration::WhileYouControlSource => {
                return Err("Duration::WhileControlled".into());
            }
            gx_ir::continuous::Duration::WhileSourceTapped
            | gx_ir::continuous::Duration::WhileAffectedHasCounter(_)
            | gx_ir::continuous::Duration::WhileAffectedTapped => {
                return Err("Duration::WhileMatches".into());
            }
            gx_ir::continuous::Duration::EndOfCombat => {
                return Err("Duration::EndOfCombat".into());
            }
            gx_ir::continuous::Duration::EndOfItsNextCombat => {
                return Err("Duration::UntilNext".into());
            }
            gx_ir::continuous::Duration::DuringAddedCombat => {
                return Err("CombatChange::OnlyAttackers".into());
            }
            gx_ir::continuous::Duration::DuringExtraTurn => {
                return Err("Duration::ExtraTurn".into());
            }
            gx_ir::continuous::Duration::DuringNextTurnOf(_) => {
                return Err("Duration::DuringNextTurn".into());
            }
            gx_ir::continuous::Duration::EndOfYourNextTurn => {
                return Err("Duration::UntilEndOfNextTurn".into());
            }
            gx_ir::continuous::Duration::WhileYouControlTappedSource => {
                return Err("Duration::Either".into());
            }
            gx_ir::continuous::Duration::UntilPaid(_) => {
                return Err("Duration::UntilPaid".into());
            }
            gx_ir::continuous::Duration::UntilSourceCast
            | gx_ir::continuous::Duration::WhileSourceInExile => {
                return Err("shape:copy until cast".into());
            }
        };
        let except = super::m1p_copytok::except(ca.get("exceptions").unwrap_or(&Value::Null))?;
        Ok(Effect::Continuous(Continuous {
            duration,
            changes: vec![Change::CopyOf(filter::obj_ref(object)?, Box::new(except))],
            on: effects::on(affected)?,
        }))
    })())
}
