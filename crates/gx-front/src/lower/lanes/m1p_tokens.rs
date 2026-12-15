//! `gx-front::lower::lanes::m1p_tokens`: the tokens a player created
//! this turn (CR 111.2, 500.4), a count of `PlayerEvent::CreatesToken` that
//! lowers to `History::TokensCreated`. `m1p_history` calls it; this lane
//! answers no hook of its own.

use super::Hooks;
use super::m1p_history::{any_object, at, history_players, is};
use crate::json::Value;
use crate::lower::{Refusal, kind, shape};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The parser kinds this lane lowers: none of its own.
pub const KINDS: &[&str] = &[];

/// No hook: [`super::m1p_history`] calls [`tokens_created`].
pub const HOOKS: Hooks = Hooks::NONE;

/// This turn's count of tokens `players` created (CR 111.2, 500.4): every
/// token is one, whoever it enters under. A count of one kind of token
/// refuses (the objects are `Any` or `Token` only).
pub(super) fn tokens_created(h: &Value, p: &Value) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    is(p, "event", "CreatesToken", "history event")?;
    let objects = at(p, "objects");
    if !(any_object(objects) || kind(objects) == Some("Token")) {
        return Err(shape("history token filter"));
    }
    match history_players(at(p, "players"))? {
        who @ PlayerSet::One(PlayerRef::You) => Ok(Expr::TurnHistory(who, History::TokensCreated)),
        _ => Err(shape("history token players")),
    }
}
