//! `gx-front::lower::lanes::m1p_tokens`: the tokens a player created
//! this turn (CR 111.2, 500.4), a count of `PlayerEvent::CreatesToken` that
//! lowers to `History::TokensCreated`; of one predefined kind (CR 111.10:
//! Treasure, Food, Clue or Blood, #5512) it lowers to the watch
//! `Expr::Watched { edge: Created, filter: Subtype(kind) }`. `m1p_history` calls it; this lane
//! answers no hook of its own.

use super::Hooks;
use super::m1p_history::{any_object, at, history_players, is};
use crate::json::Value;
use crate::lower::{Refusal, kind, shape};
use gx_ir::arith::{Expr, History, WatchEdge};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};

/// The parser kinds this lane lowers: none of its own.
pub const KINDS: &[&str] = &[];

/// No hook: [`super::m1p_history`] calls [`tokens_created`].
pub const HOOKS: Hooks = Hooks::NONE;

/// This turn's count of tokens `players` created (CR 111.2, 500.4): every
/// token is one, whoever it enters under. The objects are `Any`, `Token` or
/// one of the four [`KINDS_COUNTED`] subtypes (the controller's own count
/// only); any other filter refuses.
pub(super) fn tokens_created(h: &Value, p: &Value) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    is(p, "event", "CreatesToken", "history event")?;
    let objects = at(p, "objects");
    let named = predefined(objects);
    if !(any_object(objects) || kind(objects) == Some("Token") || named.is_some()) {
        return Err(shape("history token filter"));
    }
    match history_players(at(p, "players"))? {
        who @ PlayerSet::One(PlayerRef::You) => Ok(match named {
            Some(name) => Expr::Watched {
                edge: WatchEdge::Created,
                filter: Box::new(Filter::Subtype(name.to_owned())),
            },
            None => Expr::TurnHistory(who, History::TokensCreated),
        }),
        _ => Err(shape("history token players")),
    }
}

/// The predefined token kinds a count of one kind reads (CR 111.10).
const KINDS_COUNTED: [&str; 4] = ["Treasure", "Food", "Clue", "Blood"];

/// The kind a `Subtype` filter names, when it is one of [`KINDS_COUNTED`].
fn predefined(objects: &Value) -> Option<&'static str> {
    if kind(objects) != Some("Subtype") {
        return None;
    }
    let name = at(objects, "args").str()?;
    KINDS_COUNTED.iter().copied().find(|k| *k == name)
}
