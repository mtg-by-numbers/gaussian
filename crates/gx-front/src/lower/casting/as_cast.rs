//! `gx-front::lower::casting::as_cast`: whether, as the spell was cast, its player showed a card of some kind or
//! had a permanent of that kind (CR 601.2b, 601.2i, 608.2h).
//!
//! The first half says that the optional additional cost of the face was paid, the second was so as the spell
//! became cast. Both stand in what the spell keeps of its cast, so the pair, in either order, is one question:
//!
//! | The face | Lowers to |
//! |---|---|
//! | the optional cost of showing a card, `AsCast(Revealed(f))` and `AsCast(Controlled(set))` of you | `Casting::OptionalOr(cost, you control one of the set)` |
//! | `AnyOf` of the two, as a condition or as what the source matches | `Cond::Kicked` |
//! | the source is the first spell you cast this game (`NthCast`), on a face without an additional cost | `Casting::Noted(you have cast none)` and `Cond::KickedWith(1)` |
//!
//! [`either_pick`] reads a cost that picks one object in one of two ways and the text that reads it.
//!
//! One of the two alone, two such pairs that differ, another player or a card shown that the cost doesn't name
//! stay refused by their kind.

use crate::json::Value;
use crate::lower::history::first_of_game;
use crate::lower::lanes::paid_cast;
use crate::lower::{Refusal, args, field, kind, null};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// What the `AsCast` `v` of you says was done or so, through the filter that holds it; `None` for any other.
fn act(v: &Value) -> Option<&Value> {
    let v = if kind(v) == Some("Condition") {
        args(v)
    } else {
        v
    };
    let a = args(v);
    let yours = kind(field(a, "player")) == Some("AbilityController");
    (kind(v) == Some("AsCast") && yours).then(|| field(a, "action"))
}

/// The kind of the card shown and the set controlled in the pair `v`, in either order.
fn pair<'v>(v: &'v Value) -> Option<(&'v Value, &'v Value)> {
    let [a, b] = args(v).arr().filter(|_| kind(v) == Some("AnyOf"))? else {
        return None;
    };
    let (a, b) = (act(a)?, act(b)?);
    let two = |x: &'v Value, y: &'v Value| Some((x.get("Revealed")?, y.get("Controlled")?));
    two(a, b).or_else(|| two(b, a))
}

/// The first value anywhere in `v` of which `is` says something.
fn find<T>(v: &Value, is: fn(&Value) -> Option<T>) -> Option<(&Value, T)> {
    if let Some(x) = is(v) {
        return Some((v, x));
    }
    match v {
        Value::Arr(xs) => xs.iter().find_map(|x| find(x, is)),
        Value::Obj(m) => m.iter().find_map(|(_, x)| find(x, is)),
        _ => None,
    }
}

/// "You control one of `set`", the permanents of the battlefield that a filter names.
fn control(set: &Value) -> Option<Cond> {
    let a = args(set);
    let all = kind(set) == Some("Zone")
        && field(a, "kind").str() == Some("Permanent")
        && field(field(a, "scope"), "Shared").str() == Some("Battlefield");
    let f = crate::lower::filter::filter(field(a, "filter")).ok()?;
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            f,
            Filter::Controller(Relation::You),
        ]),
    };
    all.then(|| Cond::Compare(Num::Count(Box::new(set)), Cmp::Ge, Num::Fixed(1)))
}

/// The pair that the face of the abilities `abs` asks for and what its second half says, if the additional cost
/// `added` of the face is an optional one, to show the card that the pair names. Of a face without such a cost, that
/// its spell is the first of the game.
pub(in crate::lower) fn asked(abs: &[Value], added: Option<&Value>) -> Option<(Value, Cond)> {
    let Some(added) = added else {
        let (v, k) = abs.iter().find_map(|a| find(a, first_of_game))?;
        return Some((v.clone(), k));
    };
    let part = crate::lower::casting::optional_part(added)?;
    let named = field(part.get("Reveal")?, "filter");
    let (v, ()) = abs.iter().find_map(|a| find(a, |v| pair(v).map(|_| ())))?;
    let (shown, set) = pair(v)?;
    Some((v.clone(), control(set).filter(|_| shown == named)?))
}

/// What is noted as the spell of the face becomes cast (CR 601.2i), if its text asks.
pub(in crate::lower) fn noted() -> Option<Cond> {
    paid_cast::noted(|_, k| k.clone())
}

/// The condition that the pair `v` is on the face that asks for it: the kinds and the set are those noted. Of the
/// first spell of the game the note alone.
pub(in crate::lower) fn cond(v: &Value) -> Option<Cond> {
    if first_of_game(v).is_some() {
        // Scoped wrong lowering (CR 601.2i): the spells are counted as it resolves, itself among them.
        if crate::toggle::on("first-of-the-game-counted-as-it-resolves") {
            return first_of_game(v).map(|k| match k {
                Cond::Compare(n, op, _) => Cond::Compare(n, op, Num::Fixed(1)),
                k => k,
            });
        }
        let noted = paid_cast::noted(|own, _| own == v) == Some(true);
        return noted.then_some(Cond::KickedWith(1));
    }
    let own = pair(v)?;
    let same = paid_cast::noted(|p, _| pair(p) == Some(own)) == Some(true);
    // Scoped wrong lowering (CR 601.2i): only the cost is asked about.
    let paid = crate::toggle::on("as-cast-pair-asks-the-cost-alone");
    same.then_some(if paid {
        Cond::KickedWith(0)
    } else {
        Cond::Kicked
    })
}

/// Whether the earlier object with the arguments `a` is the one that the additional cost of the face took: "the
/// sacrificed creature", or the one chosen for it (CR 400.7j, 601.2b, 608.2h).
pub(in crate::lower) fn names_paid(a: &Value) -> bool {
    let by_cost = match field(a, "what").str() {
        Some("Sacrificed") => paid_cast::has_additional(),
        Some("Selected") => paid_cast::OWN.with(|o| o.borrow().shows_one),
        _ => false,
    };
    by_cost && null(a.get("by"))
}

/// Where the one object is that the cost `c` has its payer choose or show, and the tests it has to pass (CR 118.8,
/// 601.2b): a card of their hand, or an object of the battlefield or exile. `None` for any other cost.
fn picked_from(c: &Value) -> Option<(&str, &[Value])> {
    let [p] = field(c, "parts").arr()? else {
        return None;
    };
    if paid_cast::shows_one(c) {
        return Some((
            "Hand",
            std::slice::from_ref(field(p.get("Reveal")?, "filter")),
        ));
    }
    let act = p.get("PlayerAction")?;
    let [step] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let _ = args(step).get("result");
    let op = field(args(step), "operation");
    let o = args(op);
    let (n, set) = (field(o, "count").get("AsManyAsCan")?, field(o, "objects"));
    let tests = field(args(set), "filter");
    let you = |v: &Value| kind(field(v, "player")) == Some("AbilityController");
    let one = kind(step) == Some("Effect")
        && kind(op) == Some("ChooseObjects")
        && (kind(n), args(n).int()) == (Some("Constant"), Some(1))
        && field(o, "constraints")
            .arr()
            .is_some_and(<[Value]>::is_empty);
    (one && you(act) && you(o) && kind(set) == Some("Zone") && kind(tests) == Some("AllOf")).then(
        || {
            Some((
                field(field(args(set), "scope"), "Shared").str()?,
                args(tests).arr()?,
            ))
        },
    )?
}

/// An additional cost paid one of two ways, each with the text that follows it: choose a permanent you control of
/// a kind, or show a card of that kind in your hand or choose a warped one you own. That is one pick (CR 701.4a,
/// 118.8), and the two texts are one that reads what was picked. `None` where the ways or the texts are others.
pub(in crate::lower) fn either_pick(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let x = crate::lower::total_word::raw(a, "args").filter(|_| {
        crate::lower::total_word::raw(a, "kind").and_then(Value::str) == Some("CostOptions")
    })?;
    let [one, two] = field(x, "options").arr()? else {
        return None;
    };
    let ([c, first], [d, second]) = (one.arr()?, two.arr()?) else {
        return None;
    };
    let yours = |by: &Value, k: &str| {
        kind(by) == Some(k)
            && kind(args(by)) == Some("One")
            && kind(args(args(by))) == Some("AbilityController")
    };
    let (f, pick): (_, fn(Filter) -> CostPart) = match (picked_from(c)?, picked_from(d)?) {
        (("Battlefield", [f, by]), ("Hand", [g])) if f == g && yours(by, "ControlledBy") => {
            (f, |f| CostPart::Behold(f, 1))
        }
        // CR 702.185b: a warped card is one that the delayed trigger of its warp exiled.
        (("Battlefield", [f, by]), ("Exile", [g, warped, own]))
            if f == g
                && yours(by, "ControlledBy")
                && yours(own, "OwnedBy")
                && (kind(warped), args(warped).str()) == (Some("State"), Some("Warped")) =>
        {
            (f, CostPart::OwnOrWarped)
        }
        _ => return None,
    };
    if field(x, "keyword").str() != Some("AdditionalCost") {
        return None;
    }
    let before = paid_cast::OWN.with(|o| core::mem::replace(&mut o.borrow_mut().shows_one, true));
    let texts = [first, second].map(crate::lower::ability::ability);
    paid_cast::OWN.with(|o| o.borrow_mut().shows_one = before);
    let [Ok(text), Ok(same)] = texts else {
        return None;
    };
    let cost = crate::lower::filter::filter(f).map(|f| Cost {
        parts: vec![pick(f)],
    });
    let rule = |c| Ability::Casting(Box::new(Casting::AdditionalCost(Box::new(c))));
    (text == same).then(|| cost.map(|c| vec![rule(c), text]))
}
