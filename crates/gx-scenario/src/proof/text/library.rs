//! Words about cards a player looks at, looks for, chooses and puts away.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::words::many;
use super::{Act, Op, Sel, num, only, player, sel, variant, who};
use crate::proof::cost::cost;
use crate::template::face::{arr_at, str_at};
use gx_front::json::Value;

/// The operations on hidden zones, choices and payments.
pub(super) fn op(k: &str, a: &Value) -> Option<Vec<Op>> {
    let of = |k: &str| sel(a.get(k)?);
    let by = |k: &str| player(a.get(k)?);
    Some(vec![match k {
        "LookAt" => {
            only(a, &["objects", "player"])?;
            (by("player")? == super::Who::You).then_some(())?;
            Op::See(of("objects")?)
        }
        "Reveal" => {
            only(a, &["objects"])?;
            Op::See(of("objects")?)
        }
        "ChooseObjects" => choose(a)?,
        "Search" => search(a)?,
        "Shuffle" => shuffle(a)?,
        "ReorderLibrary" => reorder(a)?,
        "DiscardObjects" => {
            only(a, &["objects"])?;
            Op::Drop(of("objects")?)
        }
        "BindValue" => {
            only(a, &["value"])?;
            Op::Value(num(a.get("value")?)?)
        }
        "PayCost" => {
            only(a, &["cost", "optional", "player"])?;
            let may = a.get("optional") == Some(&Value::Bool(true));
            Op::Pay(by("player")?, cost(a.get("cost")?)?, may)
        }
        _ => return None,
    }])
}

fn choose(a: &Value) -> Option<Op> {
    only(a, &["constraints", "count", "objects", "player"])?;
    // "Can move there" holds for every card of a case: nothing forbids a move.
    let free = |c: &Value| variant(c).is_some_and(|(k, _)| k == "CanMoveTo");
    arr_at(a, &["constraints"])?
        .iter()
        .all(free)
        .then_some(())?;
    Some(Op::Choose(
        player(a.get("player")?)?,
        many(a.get("count")?)?,
        sel(a.get("objects")?)?,
    ))
}

fn search(a: &Value) -> Option<Op> {
    only(a, &["choices", "library_owner", "searcher"])?;
    let who = player(a.get("searcher")?)?;
    (player(a.get("library_owner")?)? == who).then_some(())?;
    let [c] = arr_at(a, &["choices"])? else {
        return None;
    };
    only(c, &["count", "filter"])?;
    Some(Op::Search(
        who,
        many(c.get("count")?)?,
        super::filt(c.get("filter")?)?,
    ))
}

fn shuffle(a: &Value) -> Option<Op> {
    only(a, &["excluding", "players"])?;
    let out = match a.get("excluding") {
        None | Some(Value::Null) => None,
        Some(s) => Some(sel(s)?),
    };
    Some(Op::Shuffle(who(a.get("players")?)?, out))
}

fn reorder(a: &Value) -> Option<Op> {
    only(a, &["chooser", "end", "library_owner", "objects", "order"])?;
    (player(a.get("chooser")?)? == super::Who::You).then_some(())?;
    (player(a.get("library_owner")?)? == super::Who::You).then_some(())?;
    let is = |k: &str, yes: &str, no: &str| match str_at(a, &[k])? {
        w if w == yes => Some(true),
        w if w == no => Some(false),
        _ => None,
    };
    let top = is("end", "Top", "Bottom")?;
    Some(Op::Order(
        sel(a.get("objects")?)?,
        top,
        is("order", "Random", "Chosen")?,
    ))
}

/// Every set of objects a choice or a search among these instructions is made from.
pub fn wanted(ops: &[Op]) -> Vec<&Op> {
    let mut out = Vec::new();
    for o in ops {
        match o {
            Op::Choose(..) | Op::Search(..) | Op::See(Sel::Top(..)) | Op::Pay(..) => out.push(o),
            Op::Do(Act::Proliferate(_)) => out.push(o),
            Op::May(b) | Op::Noted(_, b) | Op::Each(_, _, b) | Op::Later(b) => {
                out.extend(wanted(b))
            }
            Op::If(_, a, b) => out.extend(wanted(a).into_iter().chain(wanted(b))),
            _ => {}
        }
    }
    out
}
