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

use crate::lower::total_word::raw;
use super::Hooks;
use crate::json::Value;
use crate::lower::casting::as_cast;
use crate::lower::filter::cost_objects;
use crate::lower::{Refusal, args, field, kind};
use gx_ir::arith::Expr;
use gx_ir::filter::ObjRef;
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

/// This lane has no hook: its readers are asked by name.
pub const HOOKS: Hooks = Hooks::NONE;

use std::cell::{Cell, RefCell};

/// What the other abilities of a face ask of its one additional cost: looked up once ([`with_additional`]).
pub(in crate::lower) struct Own {
    /// Its ability index (when the face has one such cost), so `PaymentRef::Casting { ability: k }`
    /// resolves even when another ability (e.g. a keyword mechanic) precedes it.
    at: Option<i64>,
    /// Whether it is to show one card of a hand and nothing else, or to pick one object (CR 701.20a, 601.2b).
    pub(in crate::lower) shows_one: bool,
    /// The pair the face asks for, and what its second half says ([`as_cast::asked`]).
    noted: Option<(Value, Cond)>,
}

thread_local! {
    /// The additional cost of the face being lowered.
    pub(in crate::lower) static OWN: RefCell<Own> = const { RefCell::new(Own { at: None, shows_one: false, noted: None }) };
    /// Whether the face announces one number that is no X, and no X (CR 601.2b, 107.3a).
    static ONE_NUMBER: Cell<bool> = const { Cell::new(false) };
    /// How many objects each part of the cost read last takes, `None` for the number announced.
    static TAKEN: RefCell<Vec<Option<i32>>> = const { RefCell::new(Vec::new()) };
}

/// "Any number" where a count is.
pub(in crate::lower) const ANY_NUMBER: &str = "AnyNumber";

/// "All" where a count of counters is.
pub(in crate::lower) const ALL: &str = "All";

/// See [`ONE_NUMBER`].
pub(in crate::lower) fn one_number() -> bool {
    ONE_NUMBER.with(Cell::get)
}

/// Whether the face being lowered has an additional casting cost ([`OWN`]).
pub(in crate::lower) fn has_additional() -> bool {
    OWN.with(|o| o.borrow().at.is_some())
}

/// What cost part `p` takes: `choose` of a sacrifice, or of the one selection of a move, or how many
/// counters its one removal takes.
fn choose(p: &Value) -> &Value {
    let a = p.obj().and_then(|m| m.first()).map(|(_, a)| a);
    let a = a.unwrap_or(&Value::Null);
    let first = |k: &str| field(a, k).arr().and_then(<[Value]>::first);
    if let Some(off) = first("removals") {
        let n = field(off, "amount");
        let among = || n.get("AmongThem").unwrap_or(n);
        return n.get("Count").unwrap_or_else(among);
    }
    field(first("selections").unwrap_or(a), "choose")
}

/// Whether cost part `p` takes any number of objects.
pub(in crate::lower) fn is_any_number(p: &Value) -> bool {
    let n = choose(p);
    n.str() == Some(ANY_NUMBER) || n.get("AtLeast").is_some()
}

/// Whether cost part `p` is paid as many times as a number announced: "any number" on a card with no
/// other, or X.
fn is_announced(p: &Value) -> bool {
    let n = choose(p);
    let x = kind(field(n, "Exactly")) == Some("AnnouncedX") || n.str() == Some(ALL);
    x || (one_number() && is_any_number(p))
}

/// How many costs in `v` take any number of something, and how often an X is named.
pub(in crate::lower) fn numbers(v: &Value, cost: bool) -> (usize, usize) {
    let each = |xs: Vec<(usize, usize)>| xs.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    match v {
        Value::Str(s) if s == ANY_NUMBER => (usize::from(cost), 0),
        Value::Str(s) => (0, usize::from(["X", "AnnouncedX", "CastX"].contains(&s.as_str()))),
        Value::Arr(xs) => each(xs.iter().map(|x| numbers(x, cost)).collect()),
        Value::Obj(_) if cost && v.get("AtLeast").is_some() => (1, 0),
        Value::Obj(m) => each(m.iter().map(|(k, x)| numbers(x, cost || k == "cost")).collect()),
        _ => (0, 0),
    }
}

/// Runs `f` with what each part of `cost` takes known to the reads of it ([`announced`]).
pub(in crate::lower) fn with_cost<T>(cost: &Value, f: impl FnOnce() -> T) -> T {
    let parts = field(cost, "parts").arr().unwrap_or(&[]);
    let of = |p: &Value| {
        if is_announced(p) {
            return None;
        }
        let one = kind(field(p.get("Sacrifice").unwrap_or(&Value::Null), "objects")) == Some("One");
        Some(i32::from(one))
    };
    let parts = if parts.iter().any(is_announced) {
        parts.iter().map(of).collect()
    } else {
        Vec::new()
    };
    let prev = TAKEN.with(|t| t.replace(parts));
    let out = f();
    TAKEN.with(|t| t.replace(prev));
    out
}

/// "The number of counters removed this way", `v` naming the one cost part that took them, when a
/// number was announced for it (CR 601.2b, 608.2h).
pub(in crate::lower) fn counters_removed(v: &Value) -> Option<Num> {
    let [k] = field(v, "component").arr()? else {
        return None;
    };
    is_payment(field(v, "payment")).then_some(())?;
    let k = k.int().and_then(|k| usize::try_from(k).ok())?;
    TAKEN
        .with(|t| t.borrow().get(k).copied())?
        .is_none()
        .then_some(Num::X)
}

/// The number of objects `v` that a cost took, when a number was announced for it: the number read is
/// the one announced and paid, never a new count (CR 601.2b, 608.2h). `None` for any other set.
pub(in crate::lower) fn announced(v: &Value) -> Option<Num> {
    let sets = match kind(v)? {
        "Union" => args(v).arr()?,
        _ => std::slice::from_ref(v),
    };
    let (mut fixed, mut any) = (0, 0);
    for s in sets {
        let (payment, k, "Before", "Inputs" | "Performed") = cost_objects(s)? else {
            return None;
        };
        is_payment(payment).then_some(())?;
        match TAKEN.with(|t| t.borrow().get(usize::from(k)).copied())? {
            None => any += 1,
            Some(0) => return None,
            // Wrong lowering (scenario mutant, CR 601.2b): what the other parts take is left out.
            Some(_) if crate::toggle::on("announced-count-leaves-out-the-source") => {}
            Some(n) => fixed += n,
        }
    }
    if any != 1 {
        return None;
    }
    sets.iter().for_each(crate::fields::read);
    // Wrong lowering (scenario mutant, CR 601.2b): the number announced is read as one.
    let x = if crate::toggle::on("announced-number-read-as-one") {
        Num::Fixed(1)
    } else {
        Num::X
    };
    Some(match fixed {
        0 => x,
        n => Num::Expr(Box::new(Expr::Add(x, Num::Fixed(n)))),
    })
}

/// The members of the `AdditionalCost` ability `a`.
fn additional(a: &Value) -> Option<&Value> {
    let x = raw(a, "args")?;
    match raw(x, "ability") {
        Some(inner) => additional(inner),
        None => raw(x, "AdditionalCost"),
    }
}

/// Whether `cost` is to show one card and nothing else.
pub(in crate::lower) fn shows_one(cost: &Value) -> bool {
    let [p] = field(cost, "parts").arr().unwrap_or(&[]) else {
        return false;
    };
    raw(p, "Reveal").is_some_and(|r| {
        let part = crate::lower::ability::reveal(r);
        matches!(part, Ok(gx_ir::cost::CostPart::RevealCards { count: Some(1), .. }))
    })
}

/// "The revealed card's power" `a`, the card being the one that the additional cost of the spell showed: its
/// number as it was shown (CR 608.2h). `None` where the cost shows none.
pub(in crate::lower) fn shown(a: &Value) -> Option<Result<Expr, Refusal>> {
    if field(a, "what").str() != Some("Revealed") || !OWN.with(|o| o.borrow().shows_one) {
        return None;
    }
    let p = field(field(a, "measure"), "Of").str().and_then(crate::lower::arith::named)?;
    let plain = (["by", "filter", "result"].iter()).all(|k| *field(a, k) == Value::Null);
    Some(if plain {
        Ok(Expr::Of(p, ObjRef::Paid(0)))
    } else {
        Err(crate::lower::shape("revealed cards of a kind"))
    })
}

fn is_additional_cost(a: &Value) -> bool {
    let Some(k) = raw(a, "kind").and_then(Value::str) else {
        return false;
    };
    if k == "WithPresentation" {
        return raw(a, "args")
            .and_then(|x| raw(x, "ability"))
            .is_some_and(is_additional_cost);
    }
    k == "Casting"
        && raw(a, "args")
            .and_then(|x| raw(x, "AdditionalCost"))
            .is_some()
}

/// Runs `f` with what the face's sole `AdditionalCost` ability says recorded ([`Own`]), and whether the one number
/// it announces is no X, of its abilities or its `mana` cost.
pub(in crate::lower) fn with_additional<T>(
    abs: &[Value],
    mana: Option<&Value>,
    f: impl FnOnce() -> T) -> T {
    let mut hits = abs
        .iter()
        .enumerate()
        .filter(|(_, a)| is_additional_cost(a))
        .map(|(i, _)| i as i64);
    let sole = match (hits.next(), hits.next()) {
        (Some(i), None) => Some(i),
        _ => None,
    };
    let (any, x) = abs.iter().chain(mana).map(|a| numbers(a, false)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let one = ONE_NUMBER.with(|c| c.replace(any == 1 && x == 0));
    let added = sole.and_then(|i| additional(abs.get(usize::try_from(i).ok()?)?));
    let cost = added.and_then(|a| raw(a, "cost"));
    let own = Own {
        at: sole,
        shows_one: cost.is_some_and(shows_one),
        noted: as_cast::asked(abs, added),
    };
    let prev = OWN.with(|o| o.replace(own));
    let out = with_cost(cost.unwrap_or(&Value::Null), f);
    OWN.with(|o| o.replace(prev));
    ONE_NUMBER.with(|c| c.set(one));
    out
}

/// Whether `v` is `"Activation"` or `{"Casting": {"ability": k}}` pointing at
/// the face's sole `AdditionalCost` ability (or `0` in standalone tests; CR 400.7j).
pub(in crate::lower) fn is_payment(v: &Value) -> bool {
    if v.str() == Some("Activation") {
        return true;
    }
    let Some(ab) = field(v, "Casting").get("ability").and_then(Value::int) else {
        return false;
    };
    ab == OWN.with(|o| o.borrow().at).unwrap_or(0)
}

/// `f` of the pair that the face asks for and of what is noted for it as its spell becomes cast.
pub(in crate::lower) fn noted<T>(f: impl FnOnce(&Value, &Cond) -> T) -> Option<T> {
    OWN.with(|o| o.borrow().noted.as_ref().map(|(v, k)| f(v, k)))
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

/// Whether evidence was collected for the spell: the count `a` of it is at least 1 (`t`).
fn evidence(a: &Value, t: &Value) -> Result<Cond, Refusal> {
    let plain = (["by", "filter", "result"].iter()).all(|k| *field(a, k) == Value::Null);
    let n = field(t, "value");
    let once = kind(n) == Some("Constant")
        && args(n).int() == Some(1)
        && field(t, "comparison").str() == Some("GreaterOrEqual");
    if plain && once && field(a, "measure").str() == Some("Count") {
        // Wrong lowering (scenario mutant, CR 701.59c): it was collected however the spell was paid for.
        if crate::toggle::on("evidence-always-collected") {
            return Ok(Cond::All(Vec::new()));
        }
        Ok(Cond::Kicked)
    } else {
        Err(crate::lower::shape("evidence collected"))
    }
}

/// Lowers the matched `Compare` to `Cond::Is(ObjRef::Paid(k), f)` (`flow::compare_cond`).
///
/// "Evidence was collected" (CR 701.59c) is linked to the one optional cost of its spell.
pub(in crate::lower) fn cond(left: &Value, test: &Value) -> Option<Result<Cond, Refusal>> {
    if kind(left) == Some("Earlier") && field(args(left), "what").str() == Some("Evidence") {
        return Some(evidence(args(left), args(test)));
    }
    let (k, f) = matched_filter(left, test)?;
    Some(super::super::filter::filter(f).map(|f| Cond::Is(ObjRef::Paid(k), f)))
}

