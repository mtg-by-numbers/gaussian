//! `gx-front::lower::lanes::core_copy`: the CORE-4 lane's lowering for
//! `Change::CopyOf` (CR 707.2, 613.1a, 613.2a).
//!
//! A resolving effect whose one change is "the affected objects become a copy
//! of that object" lowers here, through the shared continuous-effect helpers:
//! the change is `Change::CopyOf(object)`, and the engine's layer-1a part
//! applies the values `gx-compile::layout::copy` has it read as the effect is
//! made. The lane answers only that exact shape: a `CopyOf` with no
//! exceptions, alone in its effect. Any exception keeps today's refusal
//! (`CopyException::*`, counted by the census), and every other shape — two
//! changes, another duration or evaluation, players as the subject — returns
//! `None`, which keeps the shared lowering and its refusal.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers (joined to `lower::lowered`): the census
/// counts `Change::CopyOf` as lowered, so a card refused by an exception or a
/// shape refuses by its own kind, never by the copy change's.
pub const KINDS: &[&str] = &["Change::CopyOf"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(copy_effect),
    ..Hooks::NONE
};

/// `CreateContinuousEffect` of one `CopyOf` change, no exceptions: the
/// shared effect helpers, with the copy change's object as the copy source.
fn copy_effect(k: &str, a: &Value) -> Answer<Effect> {
    use super::super::{args, effects, empty, filter, kind};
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
    // `CopyException::*` has no engine home yet: the shared lowering refuses
    // the change, and the census names each exception.
    if !empty(ca.get("exceptions")) {
        return None;
    }
    let object = ca.get("object")?;
    let affected = a.get("affected")?;
    Some((|| {
        // A copy with no end keeps its refusal until its scenario lands.
        match effects::check_effect(a)? {
            gx_ir::continuous::Duration::EndOfTurn => {}
            gx_ir::continuous::Duration::Indefinite => {
                return Err("Duration::Indefinite".into());
            }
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
            | gx_ir::continuous::Duration::WhileAffectedHasCounter(_) => {
                return Err("Duration::WhileMatches".into());
            }
            // A copy until your next turn keeps its own refusal (CR 611.2a, 707.2).
            gx_ir::continuous::Duration::UntilYourNextTurn => {
                return Err("Duration::UntilNextTurn".into());
            }
            gx_ir::continuous::Duration::EndOfCombat => {
                return Err("Duration::EndOfCombat".into());
            }
        }
        Ok(Effect::Continuous(Continuous {
            duration: gx_ir::continuous::Duration::EndOfTurn,
            changes: vec![Change::CopyOf(filter::obj_ref(object)?)],
            on: effects::on(affected)?,
        }))
    })())
}
