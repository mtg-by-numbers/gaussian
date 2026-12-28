//! `gx-front::lower::enter::price`: what its controller may pay as a permanent enters, and what hangs on it
//! (CR 614.1c, 614.12a, 118.12, 119.4): one part of a cost, then an `If` of whether it was paid.
//!
//! "Sacrifice a land instead. If you do, put this onto the battlefield. If you don't, put it into its owner's
//! graveyard" has no "may": whoever can pay does ([`Price::must`]).
//!
//! Design: [07-replacement.md](../../../../../docs/hld/07-replacement.md).

use super::{Refusal, args, filter, flow, kind, shape};
use crate::json::Value;
use gx_ir::cost::CostPart;
use gx_ir::enter::{Entry, Price, Priced};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The entry of `ins` when it is a payment and what hangs on it; `None` when it is anything else.
pub(super) fn read(ins: &[Value]) -> Option<Result<Entry, Refusal>> {
    let [pay, test] = ins else { return None };
    let p = args(pay)
        .get("operation")
        .filter(|o| kind(pay) == Some("Effect") && kind(o) == Some("PayCost"))?;
    Some(price(args(p), test).map(|p| Entry {
        price: Some(p),
        ..Entry::default()
    }))
}

fn price(p: &Value, test: &Value) -> Result<Price, Refusal> {
    let refuse = || shape("enter payment");
    let by_you = p
        .get("player")
        .is_some_and(|x| kind(x) == Some("AbilityController"));
    let parts = p.get("cost").and_then(|c| c.get("parts")?.arr());
    let (true, Some([part])) = (by_you && kind(test) == Some("If"), parts) else {
        return Err(refuse());
    };
    let (part, shown) = match part.get("Reveal") {
        Some(r) => revealed(r)?,
        None => (crate::lower::ability::cost_part(part)?, None),
    };
    if part == CostPart::PayLife(Num::Fixed(0)) {
        return Err(refuse());
    }
    let a = args(test);
    let c = a.get("condition").unwrap_or(&Value::Null);
    let (c, made, none) = if kind(c) == Some("Not") {
        (args(c), "otherwise", "then")
    } else {
        (c, "then", "otherwise")
    };
    let or_control = paid(c, shown.as_ref())?;
    let then = match (branch(a, made)?, branch(a, none)?) {
        (None, Some(t @ (Priced::Tapped | Priced::Buried)))
        | (Some(t @ (Priced::Counters(_) | Priced::Each(_))), None) => t,
        _ => return Err(refuse()),
    };
    let must = p.get("optional") != Some(&Value::Bool(true));
    if must && then != Priced::Buried {
        return Err(refuse());
    }
    Ok(Price {
        part,
        then,
        or_control,
        must,
    })
}

/// "Reveal one card, or any number of cards, of a kind from your hand" (CR 701.20a), and the kind.
fn revealed(r: &Value) -> Result<(CostPart, Option<Filter>), Refusal> {
    let one = |c: &Value| {
        let n = c.get("Exactly")?;
        (kind(n) == Some("Constant") && args(n).int() == Some(1)).then_some(Some(1))
    };
    let count = r
        .get("count")
        .and_then(|c| match c.str() {
            Some("AnyNumber") => Some(None),
            _ => one(c),
        })
        .filter(|_| r.get("random") != Some(&Value::Bool(true)))
        .ok_or_else(|| shape("enter payment"))?;
    let filter = filter::filter(r.get("filter").unwrap_or(&Value::Null))?;
    let part = CostPart::RevealCards {
        count,
        filter: filter.clone(),
    };
    Ok((part, Some(filter)))
}

/// Whether `c`, "it was paid", also holds when you control a permanent like the one card `shown`.
fn paid(c: &Value, shown: Option<&Filter>) -> Result<bool, Refusal> {
    let first = |c: &Value| kind(c) == Some("PaymentChosen") && args(c).int() == Some(0);
    if first(c) {
        return Ok(false);
    }
    if let (Some("AnyOf"), Some([p, control]), Some(shown)) = (kind(c), args(c).arr(), shown)
        && first(p)
        && let Cond::Compare(Num::Count(set), Cmp::Ge, Num::Fixed(1)) = flow::condition(control)?
        && let ObjSet::Zone {
            zone: Zone::Battlefield,
            players: players @ (None | Some(PlayerSet::One(PlayerRef::You))),
            filter: Filter::AllOf(mut all),
        } = *set
        && let mine = Filter::Controller(Relation::You)
        && (players.is_some() || all.contains(&mine))
    {
        all.retain(|f| *f != mine && *f != Filter::Permanent);
        if all.iter().ne([shown]) {
            return Err(shape("enter payment"));
        }
        return Ok(true);
    }
    Err(shape("enter payment"))
}

/// What the branch `k` of the `If` `a` does to the entry: nothing, or one thing a price decides.
fn branch(a: &Value, k: &str) -> Result<Option<Priced>, Refusal> {
    let refuse = || shape("enter payment");
    let list = a.get(k).and_then(|b| b.get("instructions")?.arr());
    let i = match list.unwrap_or(&[]) {
        [] => return Ok(None),
        [i] => i,
        _ => return Err(refuse()),
    };
    let change = args(i)
        .get("operation")
        .filter(|o| kind(i) == Some("Effect") && kind(o) == Some("ModifyEvent"))
        .and_then(|o| args(o).get("change"))
        .ok_or_else(refuse)?;
    if change.get("SetTapped") == Some(&Value::Bool(true)) {
        return Ok(Some(Priced::Tapped));
    }
    let to = change.get("SetDestination").and_then(Value::str);
    if to == Some("OwnersGraveyard") {
        return Ok(Some(Priced::Buried));
    }
    let put = change.get("AddCounters").ok_or_else(refuse)?;
    let plus = put
        .get("kind")
        .and_then(|k| k.get("PowerToughness")?.arr())
        .is_some_and(|p| p.iter().all(|n| n.int() == Some(1)));
    let n = put.get("amount").filter(|_| plus).ok_or_else(refuse)?;
    let small = |n: i64| u8::try_from(n).ok().filter(|&n| n > 0);
    match kind(n) {
        Some("Constant") => args(n).int().and_then(small).map(Priced::Counters),
        // "For each card revealed this way".
        Some("CountObjects") => {
            let o = args(args(n));
            let first = |c: &[Value]| matches!(c, [i] if i.int() == Some(0));
            (kind(args(n)) == Some("CostObjects")
                && o.get("component").and_then(Value::arr).is_some_and(first)
                && o.get("view").and_then(Value::str) == Some("Inputs"))
            .then_some(Priced::Each(1))
        }
        _ => None,
    }
    .map(Some)
    .ok_or_else(refuse)
}
