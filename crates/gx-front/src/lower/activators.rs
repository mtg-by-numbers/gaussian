//! `gx-front::lower::activators`: an activated ability's `limits` node (CR 602.5): who may
//! activate it, how often and when, and what its modifiers do to its cost.
//!
//! | Member | IR | CR |
//! |---|---|---|
//! | `activators` | [`Limits::any_player`]; null is the controller alone | 602.2 |
//! | `modifiers`: only your opponents may activate | [`Limits::any_player`], [`ActCond::ByAnOpponent`] | 602.2 |
//! | `once`, `once_each_turn`, `sorcery` | the limit of that name | 602.5b, 602.5d |
//! | `keyword` | `Exhaust` keeps "only once"; `Boast` and `Forecast` are a condition with once each turn | 702.177a, 702.142a, 702.57b |
//! | `keyword`: `PowerUp`, with `once` | [`ActCond::PowerUp`] | 702.193a |
//! | `condition` | [`Limits::cond`], read by [`act_cond::cond`] | 602.5b |
//! | `modifiers`: at most so many times a turn | [`ActCond::MaxPerTurn`], [`ActCond::MaxPerTurnCount`] | 602.5b |
//! | `modifiers`: generic mana less or more, by a number, under a condition | [`CostPart::ManaChange`] | 601.2f, 118.7 |
//!
//! There is one modifier at most, and a turn limit takes the condition's one place. Every other
//! node refuses `shape:activation limits`, `shape:activation cost modifier` or
//! `shape:conditional activation reduction`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{act_cond, filter::number};
use crate::json::Value;
use crate::lower::{Refusal, args, empty, kind, null, shape};
use crate::toggle;
use gx_ir::ability::{AbilitySort, ActCond, Limits};
use gx_ir::arith::Expr;
use gx_ir::cost::CostPart;
use gx_ir::filter::Filter;
use gx_ir::value::Value as Num;

/// The value of a field, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn refuse() -> Refusal {
    shape("activation limits")
}

/// The one condition of the two an ability may word, its own and how often a turn. "Only your opponents may
/// activate" takes that place too (CR 602.2).
fn one_cond(
    own: Option<ActCond>,
    most: Option<ActCond>,
    theirs: bool,
) -> Result<Option<ActCond>, Refusal> {
    let theirs = theirs.then_some(ActCond::ByAnOpponent);
    match [own, most, theirs]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => Ok(None),
        [one] => Ok(Some(one.clone())),
        _ => Err(refuse()),
    }
}

/// An activated ability's [`Limits`] and the generic cost reduction its modifiers carry (CR
/// 602.5, 601.2f). Every activated ability, equip among them, reads its limits here.
pub(super) fn limits(l: Option<&Value>) -> Result<(Limits, Option<CostPart>), Refusal> {
    let l = l.unwrap_or(&Value::Null);
    let mods = field(l, "modifiers");
    let theirs = opponents_only(mods);
    let none = Value::Arr(Vec::new());
    let mods = if theirs { &none } else { mods };
    let most = max_per_turn(mods)?;
    let red = if most.is_some() { None } else { change(mods)? };
    let any_player = any_player(l)? || theirs;
    let once = once(l)?;
    let set = |k: &str| matches!(l.get(k), Some(Value::Bool(true)));
    let mut lim = Limits {
        sorcery: set("sorcery") && !toggle::on("sorcery-restriction-dropped"),
        once_each_turn: set("once_each_turn"),
        cond: None,
        any_player,
        once,
        sort: None,
    };
    let c = field(l, "condition");
    let word = l.get("keyword").and_then(Value::str);
    // CR 702.193a: a power-up ability is once ever, and costs less the turn its source entered.
    if word == Some("PowerUp") && once && null(Some(c)) && empty(Some(mods)) {
        lim.cond = Some(ActCond::PowerUp);
        lim.sort = Some(AbilitySort::PowerUp);
        return Ok((lim, None));
    }
    if !null(l.get("keyword")) && !(word == Some("Exhaust") && once) {
        let bare = null(Some(c)) && empty(Some(mods)) && !any_player && !once;
        if !(bare && set("once_each_turn") && l.get("sorcery") == Some(&Value::Bool(false))) {
            return Err(refuse());
        }
        keyword(word, &mut lim)?;
        return Ok((lim, None));
    }
    lim.sort = (word == Some("Exhaust")).then_some(AbilitySort::Exhaust);
    let cond = if null(Some(c)) {
        None
    } else {
        Some(act_cond::cond(c)?)
    };
    lim.cond = one_cond(cond, most, theirs)?;
    if any_player && lim.cond.as_ref().is_some_and(act_cond::activators_own) {
        return Err(refuse());
    }
    // Wrong lowering (the rule-wide scenario mutant `RestrictionDropped`, CR 602.1b, 602.5): the
    // ability is offered whenever its cost can be paid.
    lim.cond = lim
        .cond
        .filter(|_| !toggle::on("activation-restriction-dropped"));
    // Wrong lowering (scenario mutant `ActivationReductionDropped`, CR 601.2f, 118.7): the full
    // cost is locked.
    Ok((
        lim,
        red.filter(|_| !toggle::on("activation-reduction-dropped")),
    ))
}

/// The keyword that is itself a limit of once each turn and a condition: boast, only if the
/// creature attacked this turn (CR 702.142a), and forecast, only during its owner's upkeep (CR
/// 702.57b; the card is in its owner's hand).
fn keyword(word: Option<&str>, lim: &mut Limits) -> Result<(), Refusal> {
    // Wrong compiles for the scenario mutants: each part of the keyword left out.
    let (cond, always, often) = match word {
        Some("Boast") => (
            ActCond::Boast,
            "boast-attack-gate-dropped",
            "boast-once-each-turn-dropped",
        ),
        Some("Forecast") => (
            ActCond::YourUpkeep,
            "forecast-any-time",
            "forecast-every-time",
        ),
        _ => return Err(refuse()),
    };
    lim.sort = (cond == ActCond::Boast).then_some(AbilitySort::Boast);
    lim.cond = (!toggle::on(always)).then_some(cond);
    lim.once_each_turn = !toggle::on(often);
    Ok(())
}

/// The one modifier of `mods`, `None` when there is none (CR 601.2f): the generic mana it takes off or
/// adds, a number read by the one reader of numbers and its condition by the one reader of conditions.
fn change(mods: &Value) -> Result<Option<CostPart>, Refusal> {
    let bad = || shape("activation cost modifier");
    let m = match mods.arr() {
        None | Some([]) => return Ok(None),
        Some([m]) if kind(m) == Some("ActivationRule") => m,
        Some(_) => return Err(bad()),
    };
    let cost = field(args(m), "Cost");
    let modifier = field(cost, "modifier");
    let (more, by) = match (modifier.get("Reduce"), modifier.get("Increase")) {
        (Some(r), None) => (false, less_mana(r)?),
        (None, Some(r)) => (true, more_mana(r).ok_or_else(bad)??),
        _ => return Err(bad()),
    };
    let c = field(cost, "condition");
    let by = if null(Some(c)) {
        by
    } else {
        Num::When(Box::new(super::flow::condition(c)?), Box::new(by))
    };
    Ok(Some(CostPart::ManaChange { more, by }))
}

/// The amount of the one reduction of `r`, of generic mana alone (CR 118.7).
fn less_mana(r: &Value) -> Result<Num, Refusal> {
    let bad = || shape("activation cost modifier");
    let [one] = field(r, "reductions").arr().unwrap_or(&[]) else {
        return Err(bad());
    };
    let l = super::casting::amount::less(one, number)?;
    if l.colour.is_some() || r.get("spill_into_generic") != Some(&Value::Bool(true)) {
        return Err(bad());
    }
    Ok(match l.count {
        None => Num::Fixed(l.each.into()),
        Some(n) if l.each == 1 => n,
        Some(n) => Num::Expr(Box::new(Expr::Mul(Num::Fixed(l.each.into()), n))),
    })
}

/// The number of times one `{1}` is added by the increase `r`; `None` for any other increase.
fn more_mana(r: &Value) -> Option<Result<Num, Refusal>> {
    let [part] = r.get("parts")?.arr()? else {
        return None;
    };
    let one = part.get("Repeated")?;
    let [symbol] = one.get("part")?.get("Mana")?.arr()? else {
        return None;
    };
    (symbol.get("Generic")?.int() == Some(1)).then(|| number(field(one, "times")))
}

/// The filter of a count of the activator's permanents, which the leg counts.
fn counted(amount: &Value) -> Option<Filter> {
    match number(amount) {
        Ok(Num::Count(set)) => act_cond::yours(*set).ok(),
        _ => None,
    }
}

/// "Activate no more than N times each turn" (CR 602.5b): a constant 1 to 8 (the engine's
/// `MAX_PER_TURN_N`) or the number of the activator's permanents passing a filter. `None` when
/// `mods` is not that one rule.
fn max_per_turn(mods: &Value) -> Result<Option<ActCond>, Refusal> {
    let Some([m]) = mods.arr() else {
        return Ok(None);
    };
    let Some(e) = args(m)
        .get("MaxPerTurn")
        .filter(|_| kind(m) == Some("ActivationRule"))
    else {
        return Ok(None);
    };
    let most = match number(e) {
        Ok(Num::Fixed(n)) => u8::try_from(n)
            .ok()
            .filter(|n| (1..=8).contains(n))
            .map(ActCond::MaxPerTurn),
        _ => counted(e).map(ActCond::MaxPerTurnCount),
    };
    most.map(Some).ok_or_else(refuse)
}

/// Whether `limits.activators` lets any player activate (CR 602.2): `false`
/// for null, `true` for `{"kind":"All"}` with no arguments, else the shared
/// `shape:activation limits` refusal.
fn any_player(l: &Value) -> Result<bool, Refusal> {
    let a = l.get("activators");
    if null(a) {
        return Ok(false);
    }
    match a {
        Some(n) if kind(n) == Some("All") && null(n.get("args")) => Ok(true),
        _ => Err(refuse()),
    }
}

/// Whether the one modifier is "only your opponents may activate this ability" (CR 602.2,
/// 102.3). Any other who is left to [`reduce`], which refuses it.
fn opponents_only(mods: &Value) -> bool {
    let Some([m]) = mods.arr() else {
        return false;
    };
    let who = field(args(m), "OnlyBy");
    kind(m) == Some("ActivationRule")
        && kind(who) == Some("OpponentsOf")
        && kind(args(who)) == Some("AbilityController")
        && null(args(who).get("args"))
}

/// Whether `limits.once` is set: "activate only once" (CR 602.5b), the
/// ability's whole life per object (CR 400.7). Anything but a boolean is the
/// shared `shape:activation limits` refusal.
fn once(l: &Value) -> Result<bool, Refusal> {
    match l.get("once") {
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(refuse()),
    }
}
