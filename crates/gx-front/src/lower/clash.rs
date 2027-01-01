//! `gx-front::lower::clash`: "clash with an opponent; if you win, ..." as
//! [`KeywordAct::Clash`] (CR 701.30a-d).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Clash { actor: One(AbilityController), opponents: OpponentsOf(AbilityController), won: [block], lost: [block] }` | `KeywordAct::Clash` with both blocks' effects | 701.30a-d |
//! | the same with `opponents: One(p)` ("clash with defending player") | the same, `with: Some(p)` | 701.30b |
//! | `PlayerRef::ClashOpponent` in a block | `PlayerRef::Bound(CLASHED)` ([`super::players`]) | 701.30b |
//!
//! The node is the controller and one other player; the won block runs only when the controller wins
//! (a tie is won by nobody), and the lost block otherwise. Both are lowered as nested bodies: their
//! reads of earlier effects name the clash's own top-level index, as an `If` arm's do
//! (`ability::nest`).
//!
//! Refused by name: another clasher or another set of opponents (`shape:clash players`), and more than
//! one block for either end (`shape:clash won`, `shape:clash lost`). The outcome read after the clash
//! (`Condition::Outcome`) keeps its kind refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); rules: [701-information.md](../../../../docs/rules/701-information.md).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::{Effect, KeywordAct};

/// Whether `v` names the ability's controller (`AbilityController`).
fn controller(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

/// The instructions of one block, or none.
fn block(b: &Value) -> &[Value] {
    b.get("instructions").and_then(Value::arr).unwrap_or(&[])
}

/// The effects of the one block of `list`, none when it is empty.
fn step(list: &Value, refused: &str) -> Result<Vec<Effect>, Refusal> {
    match list.arr().unwrap_or(&[]) {
        [] => Ok(Vec::new()),
        [b] => super::ability::instructions(block(b)),
        _ => Err(shape(refused)),
    }
}

/// Lowers the arguments `a` of `Operation::Clash` (CR 701.30): the controller clashes with one player,
/// the won block runs when they win and the lost one when they do not.
pub(crate) fn effect(a: &Value) -> Result<Effect, Refusal> {
    let keys = ["actor", "opponents", "won", "lost"];
    super::statics::check_keys(a, &keys).map_err(|_| shape("clash"))?;
    let at = |k| a.get(k).unwrap_or(&Value::Null);
    let (actor, opponents) = (at("actor"), at("opponents"));
    if kind(actor) != Some("One") || !controller(args(actor)) {
        return Err(shape("clash players"));
    }
    let with = match kind(opponents) {
        // CR 701.30b: "an opponent" is one that the controller chooses.
        Some("OpponentsOf") if controller(args(opponents)) => None,
        Some("One") => Some(super::filter::player_ref(args(opponents))?),
        _ => return Err(shape("clash players")),
    };
    let (won, lost) = (
        step(at("won"), "clash won")?,
        step(at("lost"), "clash lost")?,
    );
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Clash {
        with,
        won,
        lost,
    })))
}
