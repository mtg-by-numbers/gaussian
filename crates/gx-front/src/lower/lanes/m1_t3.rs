//! `gx-front::lower::lanes::m1_t3`: the M1T-3 lane's lowering — an activated
//! ability's "this ability costs {N} less to activate if an opponent controls
//! K or more <filter>" (CR 601.2f, 118.7) onto
//! [`gx_ir::cost::CostPart::ReduceGenericIf`].
//!
//! The release writes it as the same `limits.modifiers` node [`super::m1_t2`]
//! lowers for the unconditional form, with a non-null `condition`: an
//! `ExistsPlayer` over the ability controller's opponents whose bound player
//! controls at least K permanents of a filter (the "controls" reading, or the
//! count of the shared battlefield with a `ControlledBy` leaf naming the
//! bound player), and a reduction whose amount is a constant N. The engine leg
//! tests each opponent alone (a group of opponents never pools), and the
//! filter may hold only what `m1_t2::counted` allows. Every other condition,
//! a coloured or doubled reduction and a non-constant amount refuse by name.
//! [`super::m1_t2::reduce`] hands the conditional node here; this lane has no
//! hook or parser kind of its own.

use super::super::filter::{comparison, filter, number, scope};
use super::m1_t2::{counted, field};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::cost::CostPart;
use gx_ir::filter::{Filter, Relation, Zone};
use gx_ir::value::{Cmp, Value as Num};

use super::Hooks;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none of
/// its own, the condition's kinds belong to `m1_l17` and the shared lowering.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none, [`super::m1_t2`] calls [`reduce_if`].
pub const HOOKS: Hooks = Hooks::NONE;

fn refused() -> Refusal {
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
pub(super) fn reduce_if(cost: &Value) -> Result<CostPart, Refusal> {
    let ra = field(cost, "modifier").get("Reduce").ok_or_else(refused)?;
    if ra.get("spill_into_generic") != Some(&Value::Bool(true)) {
        return Err(refused());
    }
    let [red] = ra
        .get("reductions")
        .and_then(Value::arr)
        .ok_or_else(refused)?
    else {
        return Err(refused());
    };
    if !null(red.get("color")) {
        return Err(refused());
    }
    let Ok(Num::Fixed(amount)) = number(field(red, "amount")) else {
        return Err(refused());
    };
    let amount = u8::try_from(amount)
        .ok()
        .filter(|a| *a >= 1)
        .ok_or_else(refused)?;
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
        return Err(refused());
    }
    let b = field(a, "binding").int().ok_or_else(refused)?;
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
            return Err(refused());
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
        return Err(refused());
    }
    let Num::Fixed(k) = number(field(ta, "value"))? else {
        return Err(refused());
    };
    let (left, set) = (field(a, "left"), args(field(a, "left")));
    let za = args(set);
    if kind(left) != Some("CountObjects")
        || kind(set) != Some("Zone")
        || kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(refused());
    }
    let f = filter(field(za, "filter"))?;
    if !names_controller(&f) {
        return Err(refused());
    }
    pair(i64::from(k), f)
}

/// The count `k` (1 to 255) and the filter the leg tests with.
fn pair(k: i64, f: Filter) -> Result<(u8, Filter), Refusal> {
    let k = u8::try_from(k).ok().filter(|k| *k >= 1).ok_or_else(refused)?;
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
