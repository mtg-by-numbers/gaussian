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
//! | `modifiers`: only as an instant | [`ActCond::AsInstant`] | 602.5e |
//! | `modifiers`: X can't be 0 | [`CostPart::LeastX`] | 107.3a |
//! | `modifiers`: mana less, or generic mana more, by a number, under a condition | [`CostPart::ManaChange`] | 601.2f, 118.7 |
//! | `modifiers`: only mana of one colour on {X} | [`CostPart::XOf`] | 107.3a, 106.6 |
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
use gx_ir::effect::Mana;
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
/// activate" and "only as an instant" take that place too (CR 602.2, 602.5e).
fn one_cond(
    own: Option<ActCond>,
    most: Option<ActCond>,
    who_when: Option<ActCond>,
) -> Result<Option<ActCond>, Refusal> {
    match [own, most, who_when]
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

/// An activated ability's [`Limits`] and the cost changes its modifiers carry (CR
/// 602.5, 601.2f). Every activated ability, equip among them, reads its limits here.
pub(super) fn limits(l: Option<&Value>) -> Result<(Limits, Vec<CostPart>), Refusal> {
    let l = l.unwrap_or(&Value::Null);
    let mods = field(l, "modifiers");
    let theirs = opponents_only(mods);
    let (who_when, least) = word(mods, theirs);
    let plain = who_when.is_none() && least.is_none();
    let none = Value::Arr(Vec::new());
    let mods = if plain { mods } else { &none };
    let most = max_per_turn(mods)?;
    let red = if most.is_some() {
        Vec::new()
    } else {
        change(mods)?.into_iter().chain(least).collect()
    };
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
    let keyed = l.get("keyword").and_then(Value::str);
    // CR 702.193a: a power-up ability is once ever, and costs less the turn its source entered.
    if keyed == Some("PowerUp") && once && null(Some(c)) && plain && empty(Some(mods)) {
        lim.cond = Some(ActCond::PowerUp);
        lim.sort = Some(AbilitySort::PowerUp);
        return Ok((lim, Vec::new()));
    }
    if !null(l.get("keyword")) && !(keyed == Some("Exhaust") && once) {
        let bare = null(Some(c)) && plain && empty(Some(mods)) && !any_player && !once;
        if !(bare && set("once_each_turn") && l.get("sorcery") == Some(&Value::Bool(false))) {
            return Err(refuse());
        }
        keyword(keyed, &mut lim)?;
        return Ok((lim, Vec::new()));
    }
    lim.sort = (keyed == Some("Exhaust")).then_some(AbilitySort::Exhaust);
    let cond = if null(Some(c)) {
        None
    } else {
        Some(act_cond::cond(c)?)
    };
    lim.cond = one_cond(cond, most, who_when)?;
    if any_player && lim.cond.as_ref().is_some_and(act_cond::activators_own) {
        return Err(refuse());
    }
    // Wrong lowering (the rule-wide scenario mutant `RestrictionDropped`, CR 602.1b, 602.5): the
    // ability is offered whenever its cost can be paid.
    lim.cond = lim
        .cond
        .filter(|_| !toggle::on("activation-restriction-dropped"));
    Ok((lim, red))
}

/// What the one modifier of `mods` says when it is a word: who or when (CR 602.2, 602.5e), or the least X
/// (CR 107.3a). `theirs` says that only an opponent may activate.
fn word(mods: &Value, theirs: bool) -> (Option<ActCond>, Option<CostPart>) {
    match bare(mods) {
        _ if theirs => (Some(ActCond::ByAnOpponent), None),
        Some("AnyTimeOfInstant") => (Some(ActCond::AsInstant), None),
        Some("XNotZero") => (None, Some(CostPart::LeastX(1))),
        _ => (None, None),
    }
}

/// The one modifier of `mods` that is a word and nothing else.
fn bare(mods: &Value) -> Option<&str> {
    match mods.arr()? {
        [m] if kind(m) == Some("ActivationRule") => args(m).str(),
        _ => None,
    }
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

/// The one modifier of `mods`, nothing when there is none (CR 601.2f): the mana it takes off, of each type,
/// or the generic mana it adds, a number read by the one reader of numbers and its condition by the one reader of conditions.
fn change(mods: &Value) -> Result<Vec<CostPart>, Refusal> {
    let bad = || shape("activation cost modifier");
    let m = match mods.arr() {
        None | Some([]) => return Ok(Vec::new()),
        Some([m]) if kind(m) == Some("ActivationRule") => m,
        Some(_) => return Err(bad()),
    };
    if let Some(r) = args(m).get("RestrictMana") {
        return x_of(r).ok_or_else(bad).map(|part| vec![part]);
    }
    let cost = field(args(m), "Cost");
    let modifier = field(cost, "modifier");
    let (more, by) = match (modifier.get("Reduce"), modifier.get("Increase")) {
        (Some(r), None) => (false, less_mana(r)?),
        (None, Some(r)) => (true, vec![(None, more_mana(r).ok_or_else(bad)??)]),
        _ => return Err(bad()),
    };
    let c = field(cost, "condition");
    let cond = if null(Some(c)) {
        None
    } else {
        Some(super::flow::condition(c)?)
    };
    let part = |(colour, by)| CostPart::ManaChange {
        more,
        colour,
        by: match &cond {
            None => by,
            Some(c) => Num::When(Box::new(c.clone()), Box::new(by)),
        },
    };
    Ok(by.into_iter().map(part).collect())
}

/// "Spend only mana of a colour on X", the rule `r` (CR 107.3a, 106.6); `None` for any other limit on the mana.
fn x_of(r: &Value) -> Option<CostPart> {
    let of = super::casting::amount::mana_of(super::filter::colour(field(r, "color").str()?)?);
    (field(r, "portion").str() == Some("X")).then_some(CostPart::XOf(of))
}

/// The amounts of the reductions of `r`, each of generic mana or of a colour that spills into generic mana
/// (CR 118.7, 118.7c).
fn less_mana(r: &Value) -> Result<Vec<(Option<Mana>, Num)>, Refusal> {
    let all = field(r, "reductions").arr().unwrap_or(&[]);
    if all.is_empty() || r.get("spill_into_generic") != Some(&Value::Bool(true)) {
        return Err(shape("activation cost modifier"));
    }
    let one = |r| {
        let l = super::casting::amount::less(r, number)?;
        let by = match l.count {
            None => Num::Fixed(l.each.into()),
            Some(n) if l.each == 1 => n,
            Some(n) => Num::Expr(Box::new(Expr::Mul(Num::Fixed(l.each.into()), n))),
        };
        Ok((l.colour, by))
    };
    all.iter().map(one).collect()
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
