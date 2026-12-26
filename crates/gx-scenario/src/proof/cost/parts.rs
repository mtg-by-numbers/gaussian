//! The parts of a cost besides mana, `{T}`, life and the source's own sacrifice.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use crate::proof::text::{Filt, Num, Place, Sel, counter_kind, filt, num, only, place};
use crate::proof::text::{sel, tag, variant};
use crate::template::face::{arr_at, str_at};
use gx_front::json::Value;

/// One part of a cost (CR 118.1, 602.2b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// That many cards from the payer's hand.
    Discard(Num, Filt),
    DiscardHand,
    /// That many permanents the payer controls (CR 701.21a).
    Sacrifice(Num, Filt),
    /// Taps that many untapped permanents.
    Tap(Num, Filt),
    /// Taps creatures with at least that much power together (CR 702.122a).
    Crew(i64, Filt),
    /// Removes that many counters of a kind from the source.
    Take(String, Num),
    /// Puts that many counters of a kind on the source.
    Put(String, Num),
    Energy(Num),
    /// Moves the source.
    MoveThis(Place),
    /// Moves that many of these.
    Move(Num, Sel, Place),
}

/// The set of objects of a part that takes all of them, with no choice.
pub(super) fn whole(v: &Value, k: &str) -> Option<Sel> {
    only(v, &[k])?;
    sel(v.get(k)?)
}

/// The number and the set of a part that chooses its objects.
fn chosen(v: &Value) -> Option<(Num, Sel)> {
    only(v, &["choose", "objects"])?;
    let ("Exactly", n) = variant(v.get("choose")?)? else {
        return None;
    };
    Some((num(n)?, sel(v.get("objects")?)?))
}

/// The one selection of a part that has a list of them.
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
    Some(match k {
        "Discard" => {
            only(x, &["count", "filter"])?;
            Part::Discard(num(x.get("count")?)?, filt(x.get("filter")?)?)
        }
        "DiscardHand" => Part::DiscardHand,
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
        "RemoveCounters" => {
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
            Part::Take(counter_kind(r.get("kind")?)?, num(n)?)
        }
        "PutCounters" => {
            let [p] = x.arr()? else { return None };
            only(p, &["amount", "kind", "recipients"])?;
            let ("Objects", o) = tag(p.get("recipients")?)? else {
                return None;
            };
            (sel(o)? == Sel::This).then_some(())?;
            Part::Put(counter_kind(p.get("kind")?)?, num(p.get("amount")?)?)
        }
        "Move" => {
            only(x, &["destination", "selections"])?;
            let (to, one) = (place(x.get("destination")?)?, single(x, "selections")?);
            if whole(one, "objects") == Some(Sel::This) {
                return Some(Part::MoveThis(to));
            }
            let (n, s) = chosen(one)?;
            Part::Move(n, s, to)
        }
        _ => return None,
    })
}

/// Tapping any number of creatures with a total power of at least N.
fn crew(x: &Value) -> Option<Part> {
    only(x, &["constraints", "part"])?;
    let ("TotalProperty", t) = variant(single(x, "constraints")?)? else {
        return None;
    };
    only(t, &["amount", "comparison", "property"])?;
    let as_it_is = str_at(t, &["comparison"])? == "GreaterOrEqual";
    (as_it_is && str_at(t, &["property"])? == "Power").then_some(())?;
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
