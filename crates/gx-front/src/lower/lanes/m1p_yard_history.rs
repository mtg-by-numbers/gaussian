//! `gx-front::lower::lanes::m1p_yard_history`: this turn's use of a graveyard
//! (CR 601.2a, 602.2, 500.4): "you cast a spell from a graveyard" and "you
//! activated an ability of a card in a graveyard", as this-turn tallies.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::lower::{Refusal, args, kind, shape};
use super::m1p_history::{at, is};
use super::Hooks;
use crate::json::Value;
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers: none of its own (`m1p_history` calls it).
pub const KINDS: &[&str] = &[];

/// This lane has no hooks.
pub const HOOKS: Hooks = Hooks::NONE;

/// `v` is a cast of any spell from any player's graveyard (CR 601.2a):
/// `Cast { by: null, from: Players { players: All, zone: Graveyard } }`.
pub(super) fn cast_from_graveyard(v: &Value) -> bool {
    if kind(v) != Some("Cast") || !at(args(v), "by").is_null() {
        return false;
    }
    let from = at(args(v), "from");
    let Some(p) = from.get("Players") else {
        return false;
    };
    kind(at(p, "players")) == Some("All") && at(p, "zone").str() == Some("Graveyard")
}

/// Whether you activated an ability of a card in a graveyard this turn (CR 602.2,
/// 500.4): a `PlayerDid` of `ActivatedGraveyardAbility` for the controller in
/// `ThisTurn` is the controller's this-turn tally of such activations, at
/// least one.
pub(super) fn activated(a: &Value) -> Result<Cond, Refusal> {
    if kind(at(a, "player")) != Some("AbilityController") {
        return Err(shape("player did player"));
    }
    is(a, "window", "ThisTurn", "player did window")?;
    let who = PlayerSet::One(PlayerRef::You);
    Ok(Cond::Compare(
        Num::Expr(Box::new(Expr::TurnHistory(who, History::ActivatedFromGraveyard))),
        Cmp::Ge,
        Num::Fixed(1),
    ))
}

