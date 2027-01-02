//! The parts of a cost besides mana, `{T}`, life and the source's own sacrifice.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use crate::proof::text::{Filt, Num, Place, Sel, counter_kind, filt, num, only, place};
use crate::proof::text::{sel, tag, variant};
use crate::template::face::{arr_at, str_at};
use gx_front::json::Value;

/// One non-mana cost part (CR 118.1, 602.2b, 701.21a, 702.122a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Discard(Num, Filt),
    Sacrifice(Num, Filt),
    Tap(Num, Filt),
    Crew(i64, Filt),
    Take(String, Num),
    Energy(Num),
    MoveThis(Place),
    Move(Num, Sel, Place),
}

impl Part {
    /// Whether this cost part reads an announced X (CR 107.3a, 601.2b, 602.2b).
    pub fn reads_x(&self) -> bool {
        let is_x = |n: &Num| matches!(n, Num::X);
        match self {
            Part::Discard(n, f) | Part::Sacrifice(n, f) | Part::Tap(n, f) => is_x(n) || f.reads_x(),
            Part::Take(_, n) | Part::Energy(n) | Part::Move(n, ..) => is_x(n),
            Part::Crew(..) | Part::MoveThis(_) => false,
        }
    }
}

pub(super) fn whole(v: &Value, k: &str) -> Option<Sel> {
    sel(only(v, &[k])?.get(k)?)
}

fn single<'a>(v: &'a Value, list: &str) -> Option<&'a Value> {
    match arr_at(v, &[list])? {
        [one] => Some(one),
        _ => None,
    }
}

pub(super) fn part(k: &str, x: &Value) -> Option<Part> {
    let field = |s: Sel| match s {
        Sel::Field(f) => Some(f),
        _ => None,
    };
    let chosen = |v: &Value| {
        only(v, &["choose", "objects"])?;
        let ("Exactly", n) = variant(v.get("choose")?)? else {
            return None;
        };
        Some((num(n)?, sel(v.get("objects")?)?))
    };
    Some(match k {
        "Discard" => {
            only(x, &["count", "filter"])?;
            Part::Discard(num(x.get("count")?)?, filt(x.get("filter")?)?)
        }
        "Energy" => Part::Energy(num(x)?),
        "Sacrifice" => {
            let (n, s) = chosen(x)?;
            Part::Sacrifice(n, field(s)?)
        }
        "ChangeTapState" => {
            only(x, &["selections", "tapped"])?;
            (x.get("tapped")? == &Value::Bool(true)).then_some(())?;
            let (n, s) = chosen(single(x, "selections")?)?;
            Part::Tap(n, field(s)?)
        }
        "Constrained" => crew(x)?,
        "RemoveCounters" => remove_counters(x)?,
        "Move" => {
            only(x, &["destination", "selections"])?;
            let (to, one) = (place(x.get("destination")?)?, single(x, "selections")?);
            if whole(one, "objects") == Some(Sel::This) {
                Part::MoveThis(to)
            } else {
                let (n, s) = chosen(one)?;
                Part::Move(n, s, to)
            }
        }
        _ => return None,
    })
}

fn remove_counters(x: &Value) -> Option<Part> {
    only(x, &["removals"])?;
    let r = only(
        single(x, "removals")?,
        &["amount", "kind", "player", "recipients"],
    )?;
    let ("Count", n) = variant(r.get("amount")?)? else {
        return None;
    };
    let ("Exactly", n) = variant(n)? else {
        return None;
    };
    let ("Objects", o) = tag(r.get("recipients")?)? else {
        return None;
    };
    (sel(o)? == Sel::This).then_some(())?;
    Some(Part::Take(counter_kind(r.get("kind")?)?, num(n)?))
}

fn crew(x: &Value) -> Option<Part> {
    only(x, &["constraints", "part"])?;
    let ("TotalProperty", t) = variant(single(x, "constraints")?)? else {
        return None;
    };
    only(t, &["amount", "comparison", "property"])?;
    (str_at(t, &["comparison"])? == "GreaterOrEqual" && str_at(t, &["property"])? == "Power")
        .then_some(())?;
    let Num::Is(n) = num(t.get("amount")?)? else {
        return None;
    };
    let ("ChangeTapState", c) = variant(x.get("part")?)? else {
        return None;
    };
    only(c, &["selections", "tapped"])?;
    (c.get("tapped")? == &Value::Bool(true)).then_some(())?;
    let one = only(single(c, "selections")?, &["choose", "objects"])?;
    (str_at(one, &["choose"])? == "AnyNumber").then_some(())?;
    match sel(one.get("objects")?)? {
        Sel::Field(f) => Some(Part::Crew(n, f)),
        _ => None,
    }
}
