//! `gx-front::lower::library::zones`: a search of several zones of one player in one instruction
//! (CR 701.23a, 701.23b, 701.24a), onto [`Library::SearchZones`].
//!
//! `Search` with `also` (the graveyard, the hand or both) and `either` is "search your library
//! and/or graveyard (and/or hand)": the searcher chooses whether the library is searched, and a
//! later `Condition::Searched` of that result ([`searched`]) is `Cond::LibrarySearched`. Without
//! `either` every zone is searched. The choices are one, of up to a constant number of cards, or
//! two to five of up to one card each ([`super::pair`]'s form).
//!
//! Refused by name: a number that is not "up to" a constant or "any number" (`shape:search count`); a
//! constraint (`shape:search constraint`); a zone named twice or another zone (`shape:search also`);
//! several choices with every zone searched, where each kind's graveyard match has to be found
//! (`shape:search also`). "All cards" (`All`) finds every match of a public graveyard, "any number
//! of cards" what the searcher picks (CR 400.2, 701.23b).
//!
//! "For each card exiled from their hand this way" after such a search ([`body`]): the cards in that
//! hand are counted as the found cards leave, and again as the number is read; the difference is
//! what left (CR 608.2c, 608.2h). Nothing else changes a hand between the two.

use super::{count, field, seats};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::filter::filter;
use crate::lower::players::took::{bind_as, has_kind, node, obj};
use crate::lower::{Refusal, args, empty, kind, shape};
use gx_ir::effect::Effect;
use gx_ir::flow::Cond;
use gx_ir::library::{Library, SearchZones};

/// The most kinds of card one search asks for.
const MAX_CHOICES: usize = 5;

/// The `Search` with arguments `a`, which names zones in `also`.
pub(super) fn search(a: &Value) -> Result<Library, Refusal> {
    let (mut graveyard, mut hand) = (false, false);
    for z in field(a, "also").arr().unwrap_or(&[]) {
        let named = match z.str() {
            Some("Graveyard") => &mut graveyard,
            Some("Hand") => &mut hand,
            _ => return Err(shape("search also")),
        };
        if core::mem::replace(named, true) {
            return Err(shape("search also"));
        }
    }
    let asked = matches!(a.get("either"), Some(Value::Bool(true)));
    let choices = field(a, "choices").arr().unwrap_or(&[]);
    if choices.is_empty() || choices.len() > MAX_CHOICES || (choices.len() > 1 && !asked) {
        return Err(shape("search also"));
    }
    let mut filters = Vec::with_capacity(choices.len());
    let (mut max, mut every) = (1, false);
    for c in choices {
        if !empty(c.get("constraints")) {
            return Err(shape("search constraint"));
        }
        every = field(c, "count").str() == Some("All");
        let (n, exact) = if every {
            (u8::MAX, false)
        } else {
            count(field(c, "count"))?
        };
        if exact || (choices.len() > 1 && n != 1) {
            return Err(shape("search count"));
        }
        max = n;
        filters.push(filter(field(c, "filter"))?);
    }
    let (searcher, owner) = seats(a)?;
    Ok(Library::SearchZones(Box::new(SearchZones {
        searcher,
        owner,
        asked,
        graveyard,
        hand,
        filters,
        max,
        every,
        into: 0,
    })))
}

/// `Condition::Searched(r)`, "if you search your library this way" (CR 701.24a, 608.2c): of the
/// search most recently walked only.
pub(crate) fn searched(c: &Value) -> Result<Cond, Refusal> {
    let r = args(c).int().and_then(|n| u8::try_from(n).ok());
    if !r.is_some_and(super::live_search) {
        return Err(shape("searched"));
    }
    Ok(Cond::LibrarySearched)
}

/// The operation and the result number of the instruction `x`.
fn step(x: &Value) -> Option<(&Value, i64)> {
    let a = args(x);
    (kind(x) == Some("Effect")).then_some((field(a, "operation"), field(a, "result").int()?))
}

/// Whose zones the search `x` looks in, the hand among them, and its result number.
fn searched_hand(x: &Value) -> Option<(&Value, i64)> {
    let (op, found) = step(x).filter(|(op, _)| kind(op) == Some("Search"))?;
    let zones = field(args(op), "also").arr()?;
    let hand = zones.iter().any(|z| z.str() == Some("Hand"));
    hand.then_some((field(args(op), "library_owner"), found))
}

/// The number of cards in the hand of `player`, now.
fn cards_in_hand(player: &Value) -> Value {
    let whose = obj(&[
        ("players", node("One", player.clone())),
        ("zone", Value::Str("Hand".into())),
    ]);
    let cards = obj(&[
        ("filter", obj(&[("kind", Value::Str("Any".into()))])),
        ("kind", Value::Str("Card".into())),
        ("scope", obj(&[("Players", whose)])),
    ]);
    node("CountObjects", node("Zone", cards))
}

/// Whether `v` counts the cards the step `res` moved from a hand.
fn left_hand(v: &Value, res: i64) -> bool {
    let set = args(args(v));
    let of = args(field(set, "objects"));
    kind(v) == Some("CountObjects")
        && kind(args(v)) == Some("InZone")
        && field(set, "zone").str() == Some("Hand")
        && kind(field(set, "objects")) == Some("Transition")
        && field(of, "phase").str() == Some("Before")
        && field(of, "result").int() == Some(res)
}

/// `v` with each count of the cards the step `res` moved from a hand as `n`.
fn with_number(v: &Value, res: i64, n: &Value) -> Value {
    if left_hand(v, res) {
        return n.clone();
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), with_number(x, res, n)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| with_number(x, res, n)).collect()),
        _ => v.clone(),
    }
}

/// A body that counts the cards its search's move took from the hand it searched (module docs);
/// `None` for every other body.
pub(in crate::lower) fn body(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    let at = ins.iter().position(|x| searched_hand(x).is_some())?;
    let (owner, found) = searched_hand(ins.get(at)?)?;
    let (before, rest) = ins.split_at_checked(at + 1)?;
    let (moved, after) = rest.split_first()?;
    let (op, res) = step(moved)?;
    let set = field(args(op), "objects");
    if kind(op) != Some("Move")
        || kind(set) != Some("Selected")
        || args(set).int() != Some(found)
        || ins.iter().any(|x| has_kind(x, "BindValue"))
    {
        return None;
    }
    let was = node("BoundValue", Value::Int(0));
    let number = if crate::toggle::on("hand-exile-counts-every-zone") {
        // Wrong lowering (scenario mutant, CR 608.2h): every card moved counts.
        let all = [
            ("phase", Value::Str("After".into())),
            ("result", Value::Int(res)),
        ];
        node("CountObjects", node("Transition", obj(&all)))
    } else {
        node("Subtract", Value::Arr(vec![was, cards_in_hand(owner)]))
    };
    let new: Vec<Value> = after.iter().map(|x| with_number(x, res, &number)).collect();
    if new == after {
        return None;
    }
    let mut copy = before.to_vec();
    copy.push(bind_as(0, cards_in_hand(owner)));
    copy.push(moved.clone());
    copy.extend(new);
    let since = crate::fields::mark();
    let lowered = instructions(&copy);
    if lowered.is_ok() {
        let old = before.iter().zip(&copy);
        for (x, y) in old.chain(rest.iter().rev().zip(copy.iter().rev())) {
            crate::fields::read_rewritten(since, x, y);
        }
    }
    Some(lowered)
}
