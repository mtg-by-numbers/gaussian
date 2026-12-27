//! `lower::statics::gate`: "as long as you control a [filter]" (CR 611.3a,
//! 109.4) past one card type or a commander: a `Controls` condition whose
//! filter is a subtype, a colour, "another", a token or any mix of them
//! becomes `StaticCond::ControlsWhere` over the permanents its controller
//! controls. A filter part the shared filter lowering does not read keeps
//! that part's refusal; what the layer walk cannot count is decided by
//! `gx-compile::statics::gate`.

use super::super::filter::{and, filter};
use super::super::lanes::{m1p_history, sb_draws};
use super::super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation};
use gx_ir::statics::StaticCond;
use gx_ir::value::{Cmp, Value as Num};

/// The gate over the permanents its controller controls that pass `f`, at
/// least `n` of them (CR 611.3a, 109.4).
pub(super) fn controls_where(f: &Value, n: u8) -> Result<StaticCond, Refusal> {
    let counted = and(
        and(Filter::Permanent, filter(f)?),
        Filter::Controller(Relation::You),
    );
    Ok(StaticCond::ControlsWhere {
        filter: Box::new(counted),
        n,
    })
}

/// A condition that an opponent (or any player) controls a matching object (CR 611.3a,
/// 109.4, 102.1): an `ExistsPlayer` over all players or the controller's
/// opponents whose bound player controls at least one permanent of a filter
/// becomes one `StaticCond::ControlsWhere` over the battlefield, with an
/// opponent controller part for opponents and either controller for all
/// players. `None` when `c` is no such reading (the caller keeps its own
/// refusal). At least two must share one controller, which one count cannot
/// say, so only one is read; a filter that names a controller of its own is
/// refused too.
pub(super) fn exists_controls(c: &Value) -> Option<StaticCond> {
    let a = args(c);
    let players = a.get("players")?;
    let opponents = match kind(players) {
        Some("All") => false,
        Some("OpponentsOf") if kind(args(players)) == Some("AbilityController") => true,
        _ => return None,
    };
    let b = a.get("binding")?.int()?;
    let v = crate::lower::flow::controls(a.get("condition")?)?;
    if kind(v.player) != Some("Bound") || args(v.player).int() != Some(b) || v.minimum != 1 {
        return None;
    }
    if !opponents {
        return anyones(v.filter, 1);
    }
    let f = filter(v.filter).ok().filter(|f| !names_controller(f))?;
    let theirs = Filter::Controller(Relation::Opponent);
    Some(StaticCond::ControlsWhere {
        filter: Box::new(and(and(Filter::Permanent, f), theirs)),
        n: 1,
    })
}

/// The gate over the permanents that pass `f`, whoever controls them, at least `n` of them (CR
/// 611.3a, 109.2). `None` for a filter that names a controller.
pub(super) fn anyones(f: &Value, n: u8) -> Option<StaticCond> {
    let f = filter(f).ok().filter(|f| !names_controller(f))?;
    let who = Filter::AnyOf(vec![
        Filter::Controller(Relation::You),
        Filter::Controller(Relation::Opponent),
    ]);
    Some(StaticCond::ControlsWhere {
        filter: Box::new(and(and(Filter::Permanent, f), who)),
        n,
    })
}

/// "During turns other than yours" (CR 102.1, 500.1, 611.3a): an `ExistsPlayer`
/// over the other players, or the opponents, whose bound player is the active
/// player. Some other player is active exactly when the static's controller is
/// not, so it is the negation of the "during your turn" gate and no gate of its
/// own. `None` when `c` is no such reading.
pub(super) fn other_turn(c: &Value) -> Option<StaticCond> {
    let a = args(c);
    let players = a.get("players")?;
    if !matches!(kind(players), Some("OthersThan" | "OpponentsOf"))
        || kind(args(players)) != Some("AbilityController")
    {
        return None;
    }
    let b = a.get("binding")?.int()?;
    let active = a.get("condition")?;
    let bound = kind(active) == Some("PlayerIsActive")
        && kind(args(active)) == Some("Bound")
        && args(args(active)).int() == Some(b);
    bound.then(|| StaticCond::Not(Box::new(StaticCond::DuringYourTurn)))
}

/// Whether `f` names a controller or an owner anywhere.
fn names_controller(f: &Filter) -> bool {
    match f {
        Filter::Controller(_) | Filter::Owner(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(names_controller),
        Filter::Not(x) => names_controller(x),
        _ => false,
    }
}

/// A condition that `n` or more events happened this turn (CR 611.3a, 500.4): an
/// `EventHistory` count compared with a constant lowers, through the tally the
/// activation condition reads (`lanes::m1p_history::activation`), to
/// `StaticCond::TurnHistory` of the controller's own tally. `None` when `left`
/// is no event history; a tally of another player, a comparison other than
/// "at least" or another measure, window or object filter refuses.
pub(super) fn turn_history(left: &Value, n: u8) -> Option<Result<StaticCond, Refusal>> {
    // CR 121.2: "you have drawn two or more cards this turn", the seat's own
    // draw tally (`lanes::sb_draws`); the other tallies it reads are not a
    // static's.
    if let Some(r) = sb_draws::number(left) {
        return Some(r.and_then(|v| match v {
            Num::Expr(e) => match *e {
                Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h @ History::Draws) => {
                    Ok(StaticCond::TurnHistory(h, n))
                }
                _ => Err(shape("static turn history players")),
            },
            _ => Err(shape("static turn history players")),
        }));
    }
    let tally = m1p_history::activation(left, Cmp::Ge, i32::from(n))?;
    Some(tally.and_then(|t| match t.who {
        PlayerSet::One(PlayerRef::You) => Ok(match t.history {
            m1p_history::Tally::Kept(h) => StaticCond::TurnHistory(h, t.n),
            m1p_history::Tally::Watch(edge, f) => StaticCond::Watched(edge, f, t.n),
        }),
        _ => Err(shape("static turn history players")),
    }))
}

/// A condition that `n` or more cards are in your graveyard (CR 611.3a, 404.1):
/// a `CountObjects` over the cards in the ability controller's own graveyard
/// becomes `StaticCond::YardAtLeast` over the cards its filter accepts.
/// `None` when `v` counts any other set (the caller keeps its own reading);
/// a graveyard count with a key this lowering does not read refuses
/// `shape:static count`, and a filter part the shared filter lowering does
/// not read keeps that part's refusal.
pub(super) fn yard_at_least(v: &Value, n: u8) -> Option<Result<StaticCond, Refusal>> {
    let set = args(v);
    let a = args(set);
    let scope = a.get("scope")?.get("Players")?;
    if kind(set) != Some("Zone") || scope.get("zone").and_then(Value::str) != Some("Graveyard") {
        return None;
    }
    let players = scope.get("players").unwrap_or(&Value::Null);
    let yours = kind(players) == Some("One") && kind(args(players)) == Some("AbilityController");
    if !yours
        || !super::keys_are(a, &["filter", "kind", "scope"])
        || !super::keys_are(scope, &["players", "zone"])
        || a.get("kind").and_then(Value::str) != Some("Card")
    {
        return Some(Err(shape("static count")));
    }
    let f = a.get("filter").unwrap_or(&Value::Null);
    Some(filter(f).map(|filter| StaticCond::YardAtLeast {
        filter: Box::new(filter),
        n,
    }))
}

/// Whether `set` is every card of the ability controller's own `zone`
/// (CR 404.1, 402.1): `None` for another zone or set, `Some(false)` for this
/// zone narrowed by a filter, another player's or with a key not read.
fn own_cards(set: &Value, zone: &str) -> Option<bool> {
    let a = args(set);
    let scope = a.get("scope")?.get("Players")?;
    if kind(set) != Some("Zone") || scope.get("zone").and_then(Value::str) != Some(zone) {
        return None;
    }
    let players = scope.get("players").unwrap_or(&Value::Null);
    let yours = kind(players) == Some("One") && kind(args(players)) == Some("AbilityController");
    let any = kind(a.get("filter").unwrap_or(&Value::Null)) == Some("Any");
    Some(
        yours
            && any
            && super::keys_are(a, &["filter", "kind", "scope"])
            && super::keys_are(scope, &["players", "zone"])
            && a.get("kind").and_then(Value::str) == Some("Card"),
    )
}

/// A condition that `n` or more card types are among the cards in your
/// graveyard (CR 611.3a, 205.2a, 709.4): a `CountDistinct` of `CardTypes`
/// over every card of the ability controller's own graveyard becomes
/// `StaticCond::YardTypesAtLeast`. `None` for any other count (the caller
/// keeps its refusal); a graveyard narrowed by a filter, or another player's,
/// refuses `shape:static card types`.
pub(super) fn yard_types_at_least(v: &Value, n: u8) -> Option<Result<StaticCond, Refusal>> {
    let a = args(v);
    if a.get("property").and_then(Value::str) != Some("CardTypes")
        || !super::keys_are(a, &["objects", "property"])
    {
        return None;
    }
    match own_cards(a.get("objects").unwrap_or(&Value::Null), "Graveyard")? {
        true => Some(Ok(StaticCond::YardTypesAtLeast(n))),
        false => Some(Err(shape("static card types"))),
    }
}

/// "You have `n` or more cards in hand" (CR 611.3a, 402.1): a `CountObjects`
/// of every card of the ability controller's own hand becomes
/// `StaticCond::HandAtLeast`. `None` when `v` counts any other set; a hand
/// narrowed by a filter, or another player's, refuses `shape:static count`.
pub(super) fn hand_at_least(v: &Value, n: u8) -> Option<Result<StaticCond, Refusal>> {
    match own_cards(args(v), "Hand")? {
        true => Some(Ok(StaticCond::HandAtLeast(n))),
        false => Some(Err(shape("static count"))),
    }
}

/// "Your devotion to the colours is at least `n`" (CR 700.5, 611.3a): the
/// devotion the shared number lowering reads (`lanes::m1_thisway::devotion`),
/// of the ability's controller alone.
pub(super) fn devotion_at_least(v: &Value, n: u8) -> Result<StaticCond, Refusal> {
    match crate::lower::lanes::m1_thisway::devotion(v)? {
        Num::Expr(e) => match *e {
            Expr::Devotion(mask) => Ok(StaticCond::DevotionAtLeast(mask, n)),
            _ => Err(shape("mana symbols")),
        },
        _ => Err(shape("mana symbols")),
    }
}
