//! `gx-front::lower::casting::amount`: non-constant `ReduceCost` amounts
//! (CR 601.2f, 118.7a): living opponents, scaled object counts, filtered
//! battlefield power sums, and this-turn tallies / watched attack tallies.

use crate::json::Value;
use crate::lower::filter::colour;
use crate::lower::{Refusal, kind, shape};
use gx_ir::arith::{Expr, History};
use gx_ir::casting::Casting;
use gx_ir::effect::Mana;
use gx_ir::filter::{Colour, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value as IrValue;

fn mana_of(c: Colour) -> Mana {
    match c {
        Colour::W => Mana::W,
        Colour::U => Mana::U,
        Colour::B => Mana::B,
        Colour::R => Mana::R,
        Colour::G => Mana::G,
    }
}

/// Splits `Multiply([Const(k), x])` or `Multiply([x, Const(k)])` with `k` in `1..=255`.
fn scaled_amount(v: &Value) -> (u8, &Value) {
    let const_u8 = |x: &Value| {
        (kind(x) == Some("Constant"))
            .then(|| x.get("args").and_then(Value::int))
            .flatten()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|&n| n > 0)
    };
    if kind(v) == Some("Multiply")
        && let Some([a, b]) = v.get("args").and_then(Value::arr)
    {
        if let Some(k) = const_u8(a) {
            return (k, b);
        }
        if let Some(k) = const_u8(b) {
            return (k, a);
        }
    }
    (1, v)
}

/// One reduction counted by the caster's living opponents (CR 601.2f, 118.7a,
/// 102.3, 800.4a): `CountPlayers(OpponentsOf(AbilityController))`, optionally
/// scaled by a constant factor `1..=255`.
pub(super) fn reduce_per_opponent(r: &Value) -> Result<Option<Casting>, Refusal> {
    let Some(a) = r.get("amount") else {
        return Ok(None);
    };
    let (k, inner) = scaled_amount(a);
    let opps = kind(inner) == Some("CountPlayers")
        && inner.get("args").is_some_and(|p| {
            kind(p) == Some("OpponentsOf")
                && p.get("args")
                    .is_some_and(|c| kind(c) == Some("AbilityController"))
        });
    if !opps {
        return Ok(None);
    }
    let c = match r.get("color").and_then(Value::str) {
        None => None,
        Some(c) => Some(mana_of(colour(c).ok_or_else(|| shape("cost symbol"))?)),
    };
    Ok(Some(Casting::ReducePerOpponent(vec![(c, k)])))
}

/// A this-turn spell-cast count excluding the source spell itself
/// (`Not(SameObject(Source))`), valid inside `ReduceCost` because determining
/// total cost (CR 601.2f) precedes casting commitment (CR 601.2i) and any
/// earlier cast of the same card was a distinct object (CR 400.7).
fn other_spells_cast(v: &Value) -> Option<IrValue> {
    if kind(v) != Some("EventHistory") {
        return None;
    }
    let h = v.get("args")?;
    if h.get("measure").and_then(Value::str) != Some("Occurrences")
        || h.get("window").and_then(Value::str) != Some("ThisTurn")
    {
        return None;
    }
    let s = h.get("event")?.get("Spell")?;
    if s.get("event").and_then(Value::str) != Some("Cast") {
        return None;
    }
    let sp = s.get("spells")?;
    let not_self = kind(sp) == Some("Not")
        && sp.get("args").is_some_and(|x| {
            kind(x) == Some("SameObject")
                && x.get("args").is_some_and(|o| kind(o) == Some("Source"))
        });
    if !not_self {
        return None;
    }
    let who = match crate::lower::filter::player_set(s.get("players")?).ok()? {
        p @ (PlayerSet::All | PlayerSet::One(PlayerRef::You)) => p,
        _ => return None,
    };
    Some(IrValue::Expr(Box::new(Expr::TurnHistory(
        who,
        History::SpellsCast,
    ))))
}

/// One uncoloured reduction counted by a supported value expression, optionally
/// scaled by a constant `1..=255` (CR 601.2f, 118.7a): a zone object count
/// (when scaled), a battlefield total power sum over a filter, or a this-turn
/// tally / watched tally of the controller or every seat.
pub(super) fn reduce_by_expr(r: &Value) -> Option<IrValue> {
    if !matches!(r.get("color"), None | Some(Value::Null)) {
        return None;
    }
    let (k, inner) = scaled_amount(r.get("amount")?);
    let base = match kind(inner)? {
        "CountObjects" if k > 1 => {
            let set = crate::lower::filter::set(inner.get("args")?).ok()?;
            matches!(set, ObjSet::Zone { .. }).then(|| IrValue::Count(Box::new(set)))?
        }
        "Aggregate" => {
            let IrValue::Expr(e) = crate::lower::filter::number(inner).ok()? else {
                return None;
            };
            match &*e {
                Expr::Sum(
                    Prop::Power,
                    ObjSet::Zone {
                        zone: Zone::Battlefield,
                        players: None,
                        ..
                    },
                ) => IrValue::Expr(e),
                _ => return None,
            }
        }
        "EventHistory" => {
            if let Some(v) = other_spells_cast(inner) {
                v
            } else {
                let IrValue::Expr(e) = crate::lower::filter::number(inner).ok()? else {
                    return None;
                };
                match &*e {
                    Expr::TurnHistory(PlayerSet::One(PlayerRef::You) | PlayerSet::All, _)
                    | Expr::Watched { .. }
                    | Expr::WatchedBy {
                        who: PlayerSet::All,
                        ..
                    } => IrValue::Expr(e),
                    _ => return None,
                }
            }
        }
        _ => return None,
    };
    Some(if k == 1 {
        base
    } else {
        IrValue::Expr(Box::new(Expr::Mul(IrValue::Fixed(i32::from(k)), base)))
    })
}
