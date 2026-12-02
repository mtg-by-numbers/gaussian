//! `gx-front::lower::sacrifice`: the sacrifice lowering family: players
//! sacrificing battlefield permanents they control (CR 701.21a, 101.4).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Sacrifice { players, objects: battlefield Zone, choose: null }` | `Effect::Sacrifice { players, set, one: false }` |
//! | `Sacrifice { players, objects: battlefield Zone, choose: AsManyAsCan(1) }` | `Effect::Sacrifice { players, set, one: true }` |
//!
//! Refused by name: any object set that is not a shared battlefield zone set
//! (`shape:sacrifice set`), any `choose` count other than `null` or
//! `AsManyAsCan(Constant(1))` (`shape:sacrifice count`), and any `players` or
//! filter the shared lowering refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{player_set, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, Zone};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["Operation::Sacrifice", "Count::AsManyAsCan"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "sacrifice/1";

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
    let objects = set(field(a, "objects"))?;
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
    let one = match a.get("choose") {
        None | Some(Value::Null) => false,
        Some(c) => match c.obj() {
            Some([(k, e)])
                if k == "AsManyAsCan"
                    && kind(e) == Some("Constant")
                    && args(e).int() == Some(1) =>
            {
                true
            }
            _ => return Err(shape("sacrifice count")),
        },
    };
    Ok(Effect::Sacrifice {
        players,
        set: objects,
        one,
    })
}
