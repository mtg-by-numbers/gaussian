//! `gx-front::lower::lanes::m1_z8`: the M1Z-8 lane's lowering (CR 508.7):
//! `ChangeCombat { Reselect { objects: One(Target(i)) } }` lowers to
//! `Effect::ReselectAttack(Target(i), optional)`, and one over a set of attackers to the same for each of
//! them in turn; a reselect that is `players_only` refuses `shape:change combat`. `OnlyAttackers` is a rule about the creatures as they
//! are when attackers are declared (CR 508.1c, 611.2c).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::rule::Rule;

/// This lane's hook: the reselect operation.
pub const HOOKS: Hooks = Hooks {
    effect: Some(change_combat),
    ..Hooks::NONE
};

/// One `Operation` by kind: `ChangeCombat` is this lane's; a reselect is
/// `ReselectAttack`, every other change refuses.
fn change_combat(k: &str, a: &Value) -> Answer<Effect> {
    if k != "ChangeCombat" {
        return None;
    }
    let deny = || shape("change combat");
    let change = a.get("change").unwrap_or(&Value::Null);
    if let Some(only) = change.get("OnlyAttackers") {
        return Some(only_attackers(only));
    }
    let Some(r) = change.get("Reselect") else {
        return Some(Err(deny()));
    };
    // A key this lane does not read would lower a broader change.
    if super::super::statics::check_keys(r, &["objects", "optional", "players_only"]).is_err()
        || r.get("players_only") != Some(&Value::Bool(false))
    {
        return Some(Err(deny()));
    }
    let Some(&Value::Bool(may)) = r.get("optional") else {
        return Some(Err(deny()));
    };
    let objects = r.get("objects").unwrap_or(&Value::Null);
    if kind(objects) != Some("One") {
        // CR 508.7, 608.2c: "for each of them", one after another.
        let each = super::super::each_object::fresh_binding().and_then(|k| {
            super::super::each_object::for_each_set(k, objects, true, |o| {
                Ok(vec![Effect::ReselectAttack(o, may)])
            })
        });
        return Some(each);
    }
    Some(match crate::lower::filter::obj_ref(args(objects)) {
        Ok(o @ ObjRef::Target(_)) => Ok(Effect::ReselectAttack(o, may)),
        _ => Err(deny()),
    })
}

/// Who alone can attack (CR 508.1c): in the combat phase that the instruction before it added (`during`), else for
/// the rest of the turn. Those of a description are asked as attackers are declared, so that every other creature
/// can't attack; objects that were chosen are the ones that can.
fn only_attackers(v: &Value) -> Result<Effect, Refusal> {
    super::super::statics::check_keys(v, &["during", "objects"])?;
    let duration = match v.get("during") {
        None | Some(Value::Null) => Duration::EndOfTurn,
        Some(_) => Duration::DuringAddedCombat,
    };
    let objects = v.get("objects").ok_or_else(|| shape("only attackers"))?;
    let (on, rule) = match crate::lower::filter::set(objects)? {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => {
            let creature = Filter::Type(CardType::Creature);
            let others = Filter::AllOf(vec![creature, Filter::Not(Box::new(filter))]);
            let set = ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: others,
            };
            (Recipient::Live(set), Rule::CantAttack)
        }
        those => (Recipient::Objects(those), Rule::OnlyTheseAttack),
    };
    Ok(Effect::Continuous(Continuous {
        duration,
        changes: vec![Change::Rule(Box::new(rule))],
        on,
    }))
}
