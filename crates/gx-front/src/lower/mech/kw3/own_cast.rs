//! Keywords that are a trigger on casting the spell that has them: demonstrate
//! (CR 702.144a). A part the keyword does not print refuses
//! `engine:mechanic <name>`.

use super::super::{Refusal, null};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, CopySpell, Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Demonstrate"];

/// The number the player a demonstrate names is bound to in its effects.
const OPPONENT: u8 = 0;

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let unit = ["cost", "filter", "amount"].iter().all(|k| null(x.get(k)));
    Some(if unit {
        Ok(demonstrate())
    } else {
        Err(format!("engine:mechanic {name}"))
    })
}

/// CR 702.144a: its caster may copy the spell; if they do, an opponent they
/// choose copies it too, each choosing new targets for their own copy.
fn demonstrate() -> Ability {
    let copy = |controller| {
        Effect::CopySpell(Box::new(CopySpell {
            spell: ObjRef::Source,
            controller,
            times: Num::Fixed(1),
            retarget: true,
            except: gx_ir::tokens::CopyExcept::default(),
        }))
    };
    let pick = KeywordAct::ChosePlayer {
        binding: OPPONENT,
        chooser: PlayerRef::You,
        from: PlayerSet::Opponents(PlayerRef::You),
        at_random: false,
    };
    Ability::Triggered {
        event: TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            effects: vec![Effect::May(vec![
                copy(PlayerRef::You),
                Effect::KeywordAct(Box::new(pick)),
                copy(PlayerRef::Bound(OPPONENT)),
            ])],
            ..Default::default()
        },
    }
}
