//! `gx-front::lower::lanes::m1p_tokens`: the tokens a player created
//! this turn (CR 111.2, 500.4), a count of `PlayerEvent::CreatesToken` that
//! lowers to `History::TokensCreated`. A trigger on the same event keeps its
//! refusal by name (the event's kind is exempt only inside such a count).
//! `m1p_history` calls it; this lane answers no hook of its own.

use super::Hooks;
use super::m1p_history::{any_object, at, history_players, is};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The parser kinds this lane lowers: none of its own.
pub const KINDS: &[&str] = &[];

/// No hook: [`super::m1p_history`] calls [`tokens_created`] and [`exempt`].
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

/// Counts in `v`: `[Player events of CreatesToken, those inside an
/// EventHistory that [`tokens_created`] lowers]`.
fn tally_creates_token(v: &Value, n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally_creates_token(x, n));
        return;
    }
    let Some(members) = v.obj() else {
        return;
    };
    if let Some(p) = v.get("Player")
        && at(p, "event").str() == Some("CreatesToken")
    {
        n[0] += 1;
    }
    if kind(v) == Some("EventHistory")
        && let Some(p) = at(args(v), "event").get("Player")
        && at(p, "event").str() == Some("CreatesToken")
        && tokens_created(args(v), p).is_ok()
    {
        n[1] += 1;
    }
    for (_, x) in members {
        tally_creates_token(x, n);
    }
}

/// Whether every `CreatesToken` player event in ability `a` sits in a count
/// [`tokens_created`] lowers (so the kind may be exempted), and there is one.
pub(super) fn exempt(a: &Value) -> bool {
    let mut n = [0; 2];
    tally_creates_token(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}
