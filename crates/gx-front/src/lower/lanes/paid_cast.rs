//! `gx-front::lower::lanes::paid_cast`: a spell or an activated ability that
//! tests the object its cost paid against a filter (CR 400.7j, 608.2h).
//!
//! `Compare(CountObjects(Matching(f, CostObjects(p, [k], phase, Performed))),
//! > 0 | >= 1)` lowers to `Cond::Is(ObjRef::Paid(k), f)`:
//!
//! | The payment `p` | `k` | `phase` |
//! |---|---|---|
//! | a spell's additional cost, `Casting { ability: 0 }` | 0 | `Before` |
//! | `Activation` | the cost part | `Before`; `After` for a discarded card, whose characteristics the discard leaves as they were (CR 701.9) |
//!
//! `CostObjectView::Performed` is exempted strictly inside a `Spell` or
//! `Activated` ability whose every occurrence is this matched shape ([`exempt`]).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::{ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

/// Globally lowered kinds: none; `CostObjectView::Performed` and
/// `Count::AnyNumber` are [`exempt`]ed per ability.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: sacrificing any number as a spell's additional cost
/// (`CostPart::SacrificeX`, CR 107.3a, 601.2b), reading the count sacrificed
/// as `Value::X`, and the scoped census exemptions.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    number: Some(number),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The sacrificed permanent set of a single-part any-number sacrifice spell
/// `AdditionalCost` (CR 107.3a, 601.2b, 701.21a).
fn sac_any_objects(a: &Value) -> Option<&Value> {
    if kind(a) == Some("WithPresentation") {
        return sac_any_objects(field(args(a), "ability"));
    }
    if kind(a) != Some("Casting") {
        return None;
    }
    let ac = args(a).get("AdditionalCost")?;
    if field(ac, "repetition").str() != Some("Once")
        || !matches!(field(ac, "optional"), Value::Bool(_))
    {
        return None;
    }
    let [part] = field(field(ac, "cost"), "parts").arr()? else {
        return None;
    };
    let sac = part.get("Sacrifice")?;
    let objects = field(sac, "objects");
    let bf = kind(objects) == Some("Zone")
        && kind(args(objects)) == Some("Permanent")
        && field(args(objects), "scope")
            .get("Shared")
            .and_then(Value::str)
            == Some("Battlefield");
    (field(sac, "choose").str() == Some("AnyNumber") && bf).then_some(objects)
}

/// Lowers a single-part any-number sacrifice additional cost on a spell to
/// `Casting::AdditionalCost([SacrificeX])`: X is announced from 0 up to the
/// eligible permanents controlled by the caster (CR 107.3a, 601.2b, 701.21a).
fn ability(a: &Value) -> Answer<Ability> {
    let objects = sac_any_objects(a)?;
    crate::fields::read(a);
    Some(super::super::filter::set(objects).and_then(|set| match set {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        } => {
            let cost = Cost {
                parts: vec![CostPart::SacrificeX { set }],
            };
            Ok(Ability::Casting(Box::new(Casting::AdditionalCost(
                Box::new(cost),
            ))))
        }
        _ => Err(crate::lower::shape("additional cost parts")),
    }))
}

/// Whether `v` is `CountObjects(CostObjects { Casting{0}, [0], Before, Performed })`.
fn is_cast_count(v: &Value) -> bool {
    let objs = args(v);
    let oa = args(objs);
    kind(v) == Some("CountObjects")
        && kind(objs) == Some("CostObjects")
        && oa
            .get("component")
            .and_then(Value::arr)
            .is_some_and(|xs| xs.len() == 1 && xs[0].int() == Some(0))
        && field(field(oa, "payment"), "Casting")
            .get("ability")
            .and_then(Value::int)
            == Some(0)
        && field(oa, "phase").str() == Some("Before")
        && field(oa, "view").str() == Some("Performed")
}

/// The constant factor `k` of `Multiply([Constant(k), CountObjects(CostObjects { Casting{0}, [0], Before, Performed })])`.
fn scaled_cast_count(v: &Value) -> Option<i32> {
    let [l, r] = (kind(v) == Some("Multiply")).then(|| args(v).arr())?? else {
        return None;
    };
    (kind(l) == Some("Constant") && is_cast_count(r))
        .then(|| args(l).int().and_then(|n| i32::try_from(n).ok()))
        .flatten()
}

/// Lowers `Multiply([Constant(k), CountObjects(CostObjects { Casting{0}, [0], Before, Performed })])`
/// to `Mul(Fixed(k), X)`, the count announced for `SacrificeX` (CR 107.3a, 608.2h).
fn number(v: &Value) -> Answer<Num> {
    let k = scaled_cast_count(v)?;
    crate::fields::read(v);
    Some(Ok(Num::Expr(Box::new(Expr::Mul(Num::Fixed(k), Num::X)))))
}

/// Whether `v` contains an `AnnouncedX` node anywhere.
fn has_announced_x(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(has_announced_x),
        Value::Obj(m) => kind(v) == Some("AnnouncedX") || m.iter().any(|(_, x)| has_announced_x(x)),
        _ => false,
    }
}

/// Whether `v` is `"Activation"` or `{"Casting": {"ability": 0}}` (CR 400.7j).
pub(in crate::lower) fn is_payment(v: &Value) -> bool {
    v.str() == Some("Activation")
        || field(v, "Casting").get("ability").and_then(Value::int) == Some(0)
}

/// The cost part `k` and the filter of a matched test.
fn matched_filter<'a>(left: &'a Value, test: &Value) -> Option<(u8, &'a Value)> {
    if kind(test) != Some("Compare") || kind(left) != Some("CountObjects") {
        return None;
    }
    let ta = args(test);
    let val = field(ta, "value");
    let pos = matches!(
        (field(ta, "comparison").str(), kind(val), args(val).int()),
        (Some("Greater"), Some("Constant"), Some(0))
            | (Some("GreaterOrEqual"), Some("Constant"), Some(1))
    );
    let m = args(left);
    let objs = field(args(m), "objects");
    if !pos || kind(m) != Some("Matching") || kind(objs) != Some("CostObjects") {
        return None;
    }
    let oa = args(objs);
    let [part] = field(oa, "component").arr()? else {
        return None;
    };
    let part = u8::try_from(part.int()?).ok().filter(|k| *k < 8)?;
    let phase = field(oa, "phase").str();
    let ok = field(oa, "view").str() == Some("Performed")
        && if field(oa, "payment").str() == Some("Activation") {
            matches!(phase, Some("Before" | "After"))
        } else {
            part == 0 && is_payment(field(oa, "payment")) && phase == Some("Before")
        };
    ok.then(|| (part, field(args(m), "filter")))
}

/// Lowers the matched `Compare` to `Cond::Is(ObjRef::Paid(k), f)` (`flow::compare_cond`).
pub(in crate::lower) fn cond(left: &Value, test: &Value) -> Option<Result<Cond, Refusal>> {
    let (k, f) = matched_filter(left, test)?;
    Some(super::super::filter::filter(f).map(|f| Cond::Is(ObjRef::Paid(k), f)))
}

fn tally(v: &Value, spell: bool, n: &mut [u32; 3]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, spell, n));
    }
    let Some(members) = v.obj() else { return };
    if kind(v) == Some("CostObjects") && field(args(v), "view").str() == Some("Performed") {
        n[0] += 1;
    }
    if kind(v) == Some("Compare") {
        let a = args(v);
        n[1] += u32::from(matched_filter(field(a, "left"), field(a, "test")).is_some());
    }
    if spell && scaled_cast_count(v).is_some() {
        n[2] += 1;
    }
    members.iter().for_each(|(_, x)| tally(x, spell, n));
}

fn exempt(a: &Value, k: &str) -> bool {
    // A note on how the text is shown changes no ability.
    if kind(a) == Some("WithPresentation") {
        return exempt(field(args(a), "ability"), k);
    }
    if k == "Count::AnyNumber" {
        return sac_any_objects(a).is_some();
    }
    if k != "CostObjectView::Performed" || !matches!(kind(a), Some("Spell" | "Activated")) {
        return false;
    }
    let spell = kind(a) == Some("Spell");
    let mut n = [0; 3];
    tally(a, spell, &mut n);
    if n[2] > 0 && has_announced_x(a) {
        return false;
    }
    n[0] > 0 && n[0] == n[1] + n[2]
}
