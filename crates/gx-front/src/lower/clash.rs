//! `gx-front::lower::clash`: "clash with an opponent; if you win, ..." as
//! [`KeywordAct::Clash`] (CR 701.30a-d).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `Clash { actor: One(AbilityController), opponents: OpponentsOf(AbilityController), won: [block], lost: [empty block] }` | `KeywordAct::Clash(the won block's effects)` | 701.30a-d |
//!
//! The node is the controller and the one opponent they choose; its effects
//! run only when the controller wins (a tie is won by nobody). The won block is
//! lowered as a nested body: its reads of earlier effects name the clash's own
//! top-level index, as an `If` arm's do (`ability::nest`).
//!
//! Refused by name: another clasher or another set of opponents
//! (`shape:clash players`), more than one won block (`shape:clash won`), and an
//! "otherwise" step the node cannot hold (`shape:clash otherwise`). The outcome
//! read after the clash (`Condition::Outcome`) and the trigger on winning one
//! (`PlayerEvent::WinsClash`) keep their kind refusals (#4760, PR 2).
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

/// Lowers the arguments `a` of `Operation::Clash` (CR 701.30): the controller
/// clashes with one opponent they choose, and the won block runs when they win.
pub(crate) fn effect(a: &Value) -> Result<Effect, Refusal> {
    let keys = ["actor", "opponents", "won", "lost"];
    super::statics::check_keys(a, &keys).map_err(|_| shape("clash"))?;
    let actor = a.get("actor").unwrap_or(&Value::Null);
    let opponents = a.get("opponents").unwrap_or(&Value::Null);
    // CR 701.30b: "you" clash with one of "your opponents".
    let you = kind(actor) == Some("One") && controller(args(actor));
    let theirs = kind(opponents) == Some("OpponentsOf") && controller(args(opponents));
    if !you || !theirs {
        return Err(shape("clash players"));
    }
    let lost = a.get("lost").and_then(Value::arr).unwrap_or(&[]);
    // A step for a lost (or tied) clash, "otherwise ...": the node runs effects
    // on a win only.
    if lost.iter().any(|b| !block(b).is_empty()) {
        return Err(shape("clash otherwise"));
    }
    let won = match a.get("won").and_then(Value::arr).unwrap_or(&[]) {
        [] => Vec::new(),
        [b] => super::ability::instructions(block(b))?,
        _ => return Err(shape("clash won")),
    };
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Clash(won))))
}
