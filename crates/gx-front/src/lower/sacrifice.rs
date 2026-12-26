//! `gx-front::lower::sacrifice`: the sacrifice lowering family: players
//! sacrificing battlefield permanents they control (CR 701.21a, 101.4).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Sacrifice { players, objects: battlefield Zone, choose: null }` | `Effect::Sacrifice { players, set, one: false }` |
//! | `Sacrifice { players, objects: battlefield Zone, choose: AsManyAsCan(1) }` | `Effect::Sacrifice { players, set, one: true }` |
//! | `Sacrifice { players, objects: battlefield Zone, choose: AsManyAsCan(Constant n) }`, `2 <= n <= 127` | `Effect::SacrificeN { players, set, count: n }` |
//! | `Sacrifice { players: One(AbilityController), objects: battlefield Zone, choose: AnyNumber }` | `Effect::SacrificeAny { players, set }` (CR 701.21a, 608.2d) |
//! | `Sacrifice { players: One(AbilityController), objects: One(Source), choose: null }` | `Effect::Sacrifice { players, set: One(Source), one: false }` ("sacrifice this", CR 701.21a) |
//!
//! Refused by name: any other object set that is not a shared battlefield
//! zone set (`shape:sacrifice set`), any `choose` count other than `null` or
//! `AsManyAsCan(Constant(n))` for `n` in `1..=127` (`shape:sacrifice count`), an "any
//! number" of anyone but the ability's controller (`shape:sacrifice any players`), and
//! any `players` or filter the shared lowering refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{player_set, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Operation::Sacrifice", "Count::AsManyAsCan"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "sacrifice/7";

/// Whether `n` is a count `Effect::SacrificeN` carries: the compile packs it
/// in the high byte of `CHOOSE_OBJ`'s seat operand, as an `i16` immediate.
fn count_ok(n: Option<i64>) -> bool {
    n.is_some_and(|n| (1..=127).contains(&n))
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effect an operation of kind `op_kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for every op).
pub fn effect(op_kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    (op_kind == "Sacrifice").then(|| sacrifice(a))
}

/// A `Sacrifice` operation (CR 701.21a, 101.4): players sacrifice permanents
/// of a battlefield set they control.
fn sacrifice(a: &Value) -> Result<Effect, Refusal> {
    let players = player_set(field(a, "players"))?;
    let mut objects = set(field(a, "objects"))?;
    // CR 603.2: on a self-only becomes-a-target trigger, `One(EventSubject)`
    // is the source itself (`filter::set` maps it to `EventGroup`).
    if objects == ObjSet::EventGroup && super::evsubj::subject_is_source() {
        objects = ObjSet::One(ObjRef::Source);
    }
    // CR 701.21a: "sacrifice this", "its controller sacrifices it", or
    // "enchanted permanent's controller sacrifices it".
    let single_self = objects == ObjSet::One(ObjRef::Source)
        && matches!(
            players,
            PlayerSet::One(PlayerRef::You | PlayerRef::ControllerOf(ObjRef::Source))
        );
    let single_host = matches!(
        (&objects, players),
        (
            ObjSet::One(ObjRef::AttachedToSourceLki),
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSourceLki)),
        ) | (
            ObjSet::One(ObjRef::AttachedToSource),
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource)),
        )
    );
    // CR 603.7c: what a delayed trigger holds, by you or by its own controller.
    let held = objects == ObjSet::Held
        && matches!(
            players,
            PlayerSet::One(PlayerRef::You | PlayerRef::ControllerOf(ObjRef::EventSubject))
        );
    // CR 701.21a: "then sacrifice it" naming a target the ability's controller
    // controls.
    let single_target = matches!(objects, ObjSet::One(ObjRef::Target(_)))
        && players == PlayerSet::One(PlayerRef::You);
    if (single_self || single_host || held || single_target) && field(a, "choose").is_null() {
        return Ok(Effect::Sacrifice {
            players,
            set: objects,
            one: false,
        });
    }
    if !matches!(
        objects,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    ) {
        return Err(shape("sacrifice set"));
    }
    // CR 701.21a, 608.2d: "any number of" the permanents, chosen on resolution.
    if a.get("choose").and_then(Value::str) == Some("AnyNumber") {
        if players != PlayerSet::One(PlayerRef::You) {
            return Err(shape("sacrifice any players"));
        }
        return Ok(Effect::SacrificeAny {
            players,
            set: objects,
        });
    }
    let n = match a.get("choose") {
        None | Some(Value::Null) => 0,
        Some(c) => match c.obj() {
            Some([(k, e)])
                if k == "AsManyAsCan" && kind(e) == Some("Constant") && count_ok(args(e).int()) =>
            {
                args(e).int().unwrap_or(0)
            }
            _ => return Err(shape("sacrifice count")),
        },
    };
    if n >= 2 {
        return Ok(Effect::SacrificeN {
            players,
            set: objects,
            count: n as u8,
        });
    }
    let one = n == 1;
    Ok(Effect::Sacrifice {
        players,
        set: objects,
        one,
    })
}
