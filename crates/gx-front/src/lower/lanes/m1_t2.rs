//! `gx-front::lower::lanes::m1_t2`: the M1T-2 lane's lowering — an activated
//! ability's limits (CR 602.5), its "activate only if ..." read by [`act_cond`], and its "this
//! ability costs {1} less to activate for each <filter>" modifier (CR 601.2f, 118.7) onto
//! [`gx_ir::cost::CostPart::ReduceGenericEach`].
//!
//! The release writes the reduction in `limits.modifiers`: one
//! `ActivationRule` with a `Cost` whose `condition` is null and whose `Reduce`
//! has one reduction, no colour and `spill_into_generic`, counting a
//! shared-battlefield zone of permanents. The counted filter must name the
//! ability controller (the engine leg adds exactly that controller), and after
//! dropping that leaf it may hold only a card type, a subtype, a colour or a
//! fixed power test (an `AnyOf` union of them is allowed too). The per-object amount is 1: the `Multiply` shape never appears in a
//! release reduction, so it refuses. A conditional reduction is
//! [`reduce_if`]'s ("if an opponent controls K or more"); two reductions,
//! a coloured reduction or any other modifier refuses by name.
//!
//! Every other limit (`keyword`; `once` and `activators` are `lower::activators`) keeps the shared
//! lowering's refusal: this lane answers only a limits node that carries a
//! condition or a modifier.

use super::super::act_cond::{self, counted};
use super::super::filter::{comparison, filter, number, scope};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::ability::{ActCond, Limits};
use gx_ir::cost::CostPart;
use gx_ir::filter::{Filter, Relation, Zone};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers (joined to `lower::lowered`): the
/// activation-rule modifier holds the reduction, and the change that carries
/// it. Any other modifier this lane does not lower refuses by
/// `shape:activation cost modifier` in [`reduce`], never silently dropped.
pub const KINDS: &[&str] = &[
    "ActivationRule::Cost",
    "ActivationRule::MaxPerTurn",
    "Change::ActivationRule",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    limits: Some(limits),
    ..Hooks::NONE
};

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An activated ability's [`Limits`] and any generic cost reduction carried by
/// its `limits.modifiers` (CR 602.5, 601.2f, 118.7).
///
/// Every activated ability — bare, wrapped in `WithPresentation` (CR 207.2c),
/// or `Equip` — lowers its limits here so a cost-reduction modifier is never
/// silently dropped.
pub(crate) fn activated_limits(l: Option<&Value>) -> Result<(Limits, Option<CostPart>), Refusal> {
    let lv = l.unwrap_or(&Value::Null);
    let mods = field(lv, "modifiers");
    if empty(Some(mods)) {
        return Ok((crate::lower::ability::limits(l)?, None));
    }
    let red = reduce(mods)?;
    let lim = limits_node(l, true)?;
    // Wrong lowering (scenario mutant `ActivationReductionDropped`, CR 601.2f,
    // 118.7): the generic cost reduction is dropped, so the full cost is locked.
    let red = red.filter(|_| !crate::toggle::on("activation-reduction-dropped"));
    Ok((lim, red))
}

/// An activated ability's [`Limits`] (CR 602.5) when it carries a `condition`
/// or a `modifiers` list: callers that cannot attach a reduced [`CostPart`]
/// (anything bypassing [`activated_limits`]) refuse a cost-reduction modifier
/// rather than silently dropping it. A null limits node is the shared lowering's.
fn limits(l: &Value) -> Answer<Limits> {
    if null(l.get("condition")) && empty(l.get("modifiers")) {
        return None;
    }
    Some(limits_node(Some(l), false))
}

/// [`limits`] on the node itself: the shared refusal for every limit this
/// lane does not lower.
fn limits_node(l: Option<&Value>, allow_reduce: bool) -> Result<Limits, Refusal> {
    let l = l.unwrap_or(&Value::Null);
    let any_player = crate::lower::activators::any_player(l)?;
    let once = crate::lower::activators::once(l)?;
    // An exhaust ability ("activate only once", CR 702.177a) keeps its limit.
    if !null(l.get("keyword")) && !(l.get("keyword").and_then(Value::str) == Some("Exhaust") && once) {
        return Err(shape("activation limits"));
    }
    let cond = match l.get("condition") {
        Some(c) if !c.is_null() => Some(act_cond::cond(c)?),
        _ => None,
    };
    // The limit takes the condition's one place (`Limits::cond`): a card with
    // both keeps its refusal.
    let cond = match (cond, max_per_turn(field(l, "modifiers"))?) {
        (None, Some(m)) => Some(m),
        (c, None) => c,
        (Some(_), Some(_)) => return Err(shape("activation limits")),
    };
    // The leg tests the source as its controller's permanent; another
    // player's activation (CR 602.2) would read the wrong controller.
    if any_player
        && (act_cond::names_source(cond.as_ref()) || matches!(
            cond,
            Some(
                ActCond::SourceMatches(_)
                    | ActCond::TurnHistory { .. }
                    | ActCond::Watched { .. }
                    | ActCond::TotalPower { .. }
                    | ActCond::DifferentPowers { .. }
                    | ActCond::YardWhere { .. }
                    | ActCond::YardTypes(_)
                    | ActCond::Opponent(_)
                    | ActCond::DifferentAmong { .. }
                    | ActCond::YardAndBoard { .. }
                    | ActCond::AllOf(_)
                    | ActCond::Not(_)
                    | ActCond::ExileOwned(_)
                    | ActCond::MaxPerTurnCount(_)
            )
        ))
    {
        return Err(shape("activation limits"));
    }
    // Wrong lowering (the rule-wide scenario mutant `RestrictionDropped`, CR
    // 602.1b, 602.5): the condition is dropped, so the ability is offered
    // whenever its cost can be paid.
    let cond = cond.filter(|_| !crate::toggle::on("activation-restriction-dropped"));
    // The modifier is the cost part's (`reduce`, CR 601.2f): refuse it unless
    // the caller (`activated_limits`) consumed the returned `CostPart`.
    if reduce(field(l, "modifiers"))?.is_some() && !allow_reduce {
        return Err(refused());
    }
    Ok(Limits {
        sorcery: matches!(l.get("sorcery"), Some(Value::Bool(true))),
        once_each_turn: matches!(l.get("once_each_turn"), Some(Value::Bool(true))),
        cond,
        any_player,
        once,
    })
}

/// The reduction `mods` (a `limits.modifiers` value) writes, or `None` when
/// there are no modifiers; anything else refuses. One unconditional
/// reduction, one per-object generic, counting the activator's permanents.
fn reduce(mods: &Value) -> Result<Option<CostPart>, Refusal> {
    let Some(list) = mods.arr() else {
        return Ok(None);
    };
    if list.is_empty() {
        return Ok(None);
    }
    let [m] = list else {
        return Err(shape("activation cost modifier"));
    };
    // "Activate no more than N times each turn" is no reduction
    // ([`max_per_turn`]).
    if max_per_turn(mods)?.is_some() {
        return Ok(None);
    }
    if kind(m) != Some("ActivationRule") {
        return Err(shape("activation cost modifier"));
    }
    let cost = field(args(m), "Cost");
    // "...if an opponent controls K or more" is [`reduce_if`]'s.
    if !null(cost.get("condition")) {
        return reduce_if(cost).map(Some);
    }
    let ra = field(cost, "modifier").get("Reduce").ok_or_else(refused)?;
    if ra.get("spill_into_generic") != Some(&Value::Bool(true)) {
        return Err(shape("activation cost modifier"));
    }
    let [red] = ra
        .get("reductions")
        .and_then(Value::arr)
        .ok_or_else(refused)?
    else {
        return Err(shape("activation cost modifier"));
    };
    if !null(red.get("color")) {
        return Err(shape("activation cost modifier"));
    }
    Ok(Some(CostPart::ReduceGenericEach {
        per: 1,
        filter: counted_amount(field(red, "amount"))?,
    }))
}

fn refused() -> Refusal {
    shape("activation cost modifier")
}

/// The counted filter from a `CountObjects(Zone{.., Permanent, Shared
/// Battlefield})` amount, which must name the ability controller at its top
/// level (the engine leg counts the activator's permanents, so the leaf is
/// the leg's).
pub(super) fn counted_amount(amount: &Value) -> Result<Filter, Refusal> {
    if kind(amount) != Some("CountObjects") {
        return Err(refused());
    }
    let set = args(amount);
    if kind(set) != Some("Zone") {
        return Err(refused());
    }
    let za = args(set);
    if kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(refused());
    }
    let f = filter(field(za, "filter"))?;
    if !has_controller(&f) {
        return Err(refused());
    }
    counted(f)
}

/// Whether the filter names the ability controller at the top level (the
/// engine leg counts the activator's permanents, so the leaf is the leg's).
fn has_controller(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(has_controller),
        _ => false,
    }
}

/// The limit of a modifiers list that is exactly one `ActivationRule` of
/// `MaxPerTurn`, "activate no more than N times each turn" (CR 602.5b): over
/// a constant 1 to 8 (the engine's `MAX_PER_TURN_N`), [`ActCond::MaxPerTurn`];
/// over a count of the activator's permanents ("no more times than the number
/// of X you control"), [`ActCond::MaxPerTurnCount`]; else a refusal. `None`
/// when the list holds no such rule.
fn max_per_turn(mods: &Value) -> Result<Option<ActCond>, Refusal> {
    let Some([m]) = mods.arr() else {
        return Ok(None);
    };
    let Some(e) = args(m).get("MaxPerTurn").filter(|_| kind(m) == Some("ActivationRule")) else {
        return Ok(None);
    };
    let n = (kind(e) == Some("Constant"))
        .then(|| args(e).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| (1..=8).contains(&n));
    if kind(e) == Some("CountObjects") {
        let f = counted_amount(e).map_err(|_| shape("activation limits"))?;
        return Ok(Some(ActCond::MaxPerTurnCount(f)));
    }
    n.map(|n| Some(ActCond::MaxPerTurn(n))).ok_or_else(|| shape("activation limits"))
}

fn refused_if() -> Refusal {
    shape("conditional activation reduction")
}

/// `v` with every player bound by loop `b` read as the ability's controller,
/// so the counted filter names the controller as the unconditional form does.
fn unbound(v: &Value, b: i64) -> Value {
    if kind(v) == Some("Bound") && args(v).int() == Some(b) {
        return Value::Obj(vec![(
            "kind".to_owned(),
            Value::Str("AbilityController".to_owned()),
        )]);
    }
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(|x| unbound(x, b)).collect()),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), unbound(x, b))).collect()),
        other => other.clone(),
    }
}

/// The part for one `ActivationRule::Cost` node `cost` (its `condition` is
/// not null): the constant generic reduction, and the opponent's control.
fn reduce_if(cost: &Value) -> Result<CostPart, Refusal> {
    let ra = field(cost, "modifier").get("Reduce").ok_or_else(refused_if)?;
    if ra.get("spill_into_generic") != Some(&Value::Bool(true)) {
        return Err(refused_if());
    }
    let [red] = ra
        .get("reductions")
        .and_then(Value::arr)
        .ok_or_else(refused_if)?
    else {
        return Err(refused_if());
    };
    if !null(red.get("color")) {
        return Err(refused_if());
    }
    let Ok(Num::Fixed(amount)) = number(field(red, "amount")) else {
        return Err(refused_if());
    };
    let amount = u8::try_from(amount)
        .ok()
        .filter(|a| *a >= 1)
        .ok_or_else(refused_if)?;
    Ok(CostPart::ReduceGenericIf {
        amount,
        opponent_controls: opponent_controls(field(cost, "condition"))?,
    })
}

/// "An opponent controls at least K <filter>": `ExistsPlayer` over the
/// controller's opponents, bound to the player whose permanents are counted.
fn opponent_controls(c: &Value) -> Result<(u8, Filter), Refusal> {
    let a = args(c);
    let players = field(a, "players");
    if kind(c) != Some("ExistsPlayer")
        || kind(players) != Some("OpponentsOf")
        || kind(args(players)) != Some("AbilityController")
    {
        return Err(refused_if());
    }
    let b = field(a, "binding").int().ok_or_else(refused_if)?;
    let c = unbound(field(a, "condition"), b);
    let since = crate::fields::mark();
    let lowered = counted_by(&c)?;
    // #3536: the bound opponent read as the controller of the count (CR 102.2):
    // what the count read in that copy is the release's condition, read.
    crate::fields::read_rewritten(since, field(a, "condition"), &c);
    Ok(lowered)
}

/// [`opponent_controls`]' condition `c` with the bound player as "you".
fn counted_by(c: &Value) -> Result<(u8, Filter), Refusal> {
    // The "controls" reading: one player's battlefield, at least K.
    if let Some(v) = crate::lower::flow::controls(c) {
        if kind(v.player) != Some("AbilityController") {
            return Err(refused_if());
        }
        return pair(v.minimum, filter(v.filter)?);
    }
    // The shared battlefield counted with the bound player as controller.
    let (a, t) = (args(c), field(args(c), "test"));
    let ta = args(t);
    if kind(c) != Some("Compare")
        || kind(t) != Some("Compare")
        || comparison(field(ta, "comparison"))? != Cmp::Ge
    {
        return Err(refused_if());
    }
    let Num::Fixed(k) = number(field(ta, "value"))? else {
        return Err(refused_if());
    };
    let (left, set) = (field(a, "left"), args(field(a, "left")));
    let za = args(set);
    if kind(left) != Some("CountObjects")
        || kind(set) != Some("Zone")
        || kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(refused_if());
    }
    let f = filter(field(za, "filter"))?;
    if !names_controller(&f) {
        return Err(refused_if());
    }
    pair(i64::from(k), f)
}

/// The count `k` (1 to 255) and the filter the leg tests with.
fn pair(k: i64, f: Filter) -> Result<(u8, Filter), Refusal> {
    let k = u8::try_from(k).ok().filter(|k| *k >= 1).ok_or_else(refused_if)?;
    Ok((k, counted(f)?))
}

/// Whether the filter names the counted player at its top level.
fn names_controller(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(names_controller),
        _ => false,
    }
}
