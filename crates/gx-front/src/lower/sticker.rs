//! `gx-front::lower::sticker`: a sticker sheet (CR 123.2), and what stickers and tickets add to the text.
//!
//! A sheet is no card of a deck: it has no types, no cost and no ability of its own (CR 123.2). What an ability
//! or a power/toughness sticker does to the object it is on (CR 123.7, 123.8) is lowered as the static ability
//! "this object has ..." or "this object has base power and toughness ...", with the readers any printed static
//! goes through, one static for each sticker in the order of the sheet ([`gx_ir::card::Stickers`]).
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md), the Stickers row.

use super::statics::check_keys;
use super::{Refusal, args, kind, shape};
use crate::census::Schema;
use crate::json::Value;
use crate::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::card::{Card, Stickers};
use gx_ir::change::Change;
use gx_ir::effect::{Counter, Effect, PutSticker};
use gx_ir::filter::Filter;
use gx_ir::statics::{Scope, StaticAbility};
use std::collections::BTreeSet;

/// Whether a face's card IR is a sticker sheet (its own `layout` member, under any record layout).
pub(super) fn is_sheet(card: &Value) -> bool {
    card.get("layout").is_some_and(|l| {
        crate::fields::read(l);
        l.str() == Some("StickerSheet")
    })
}

/// The stickers the data lists for the sheet `card`, in its order; the art stickers are no part of the data.
fn listed(card: &Value) -> Result<&[Value], Refusal> {
    let [data] = card.get("data").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(shape("sticker sheet"));
    };
    match (data.get("name").and_then(Value::str), data.get("value")) {
        (Some("Stickers"), Some(v)) if kind(v) == Some("Stickers") => args(v).arr(),
        _ => None,
    }
    .ok_or_else(|| shape("sticker sheet"))
}

/// The parser kinds of the abilities on the sheet's stickers.
pub(super) fn kinds(schema: &Schema, f: &FaceRec, out: &mut BTreeSet<String>) {
    if !is_sheet(&f.card) {
        return;
    }
    for s in listed(&f.card).unwrap_or(&[]) {
        let abilities = s.get("Abilities").and_then(|a| a.get("abilities"));
        for a in abilities.and_then(Value::arr).unwrap_or(&[]) {
            schema.ability(a, out);
        }
    }
}

/// The sheet `card` (CR 123.2): three names, two ability stickers and two of a size, in that order, as every
/// sheet has them. One with an ability that can't be given whole refuses, by the word of that ability.
pub(super) fn sheet(card: &Value) -> Result<Card, Refusal> {
    let bad = || shape("sticker sheet");
    let [a, b, c, first, second, small, large] = listed(card)? else {
        return Err(bad());
    };
    let name = |s: &Value| s.get("Name").and_then(Value::str).map(str::to_owned);
    let names = [a, b, c].map(|s| name(s).unwrap_or_default());
    if names.iter().any(String::is_empty) {
        return Err(bad());
    }
    let mut tickets = [0; 4];
    let mut abilities = Vec::new();
    for (i, s) in [first, second, small, large].into_iter().enumerate() {
        let (cost, changes) = match i {
            0 | 1 => given(s.get("Abilities").ok_or_else(bad)?)?,
            _ => size(s.get("PowerToughness").ok_or_else(bad)?)?,
        };
        if let Some(t) = tickets.get_mut(i) {
            *t = cost;
        }
        abilities.push(Ability::Static(StaticAbility {
            scope: Scope::This,
            changes,
            cond: None,
        }));
    }
    Ok(Card {
        abilities,
        stickers: Some(Stickers { names, tickets }),
        ..Card::default()
    })
}

/// The ticket cost of a sticker (CR 123.3c, 107.17a).
fn cost(x: &Value) -> Result<u8, Refusal> {
    let n = x.get("tickets").and_then(Value::int);
    n.and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("ticket cost"))
}

/// An ability sticker: its object has every ability on it (CR 123.7).
fn given(x: &Value) -> Result<(u8, Vec<Change>), Refusal> {
    check_keys(x, &["abilities", "tickets"])?;
    let mut out = Vec::new();
    for a in x.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
        let (a, _) = super::grant::unwrap_presentation(a);
        let (kind, what) = match kind(a) {
            Some("Keyword") => ("GrantKeyword", args(a)),
            _ => ("GrantAbility", a),
        };
        let given = node(kind, what.clone());
        out.extend(super::grant::expand(&given, super::statics::change)?);
    }
    match out.is_empty() {
        true => Err(shape("ability sticker")),
        false => Ok((cost(x)?, out)),
    }
}

/// A power/toughness sticker: its object has that base power and toughness (CR 123.8, 613.4b), as a printed "has
/// base power and toughness" does.
fn size(x: &Value) -> Result<(u8, Vec<Change>), Refusal> {
    check_keys(x, &["power", "tickets", "toughness"])?;
    let side = |k: &str| {
        let n = x
            .get(k)
            .and_then(Value::int)
            .filter(|n| (0..100).contains(n));
        let n = n.ok_or_else(|| shape("power/toughness sticker"))?;
        Ok(node("Constant", Value::Int(n)))
    };
    let both = ["power", "toughness"].map(|k| side(k).map(|v| (k.to_owned(), v)));
    let both = both.into_iter().collect::<Result<_, Refusal>>()?;
    let set = super::statics::change(&node("SetBasePowerToughness", Value::Obj(both)))?;
    Ok((cost(x)?, vec![set]))
}

/// The tree node `kind` with the arguments `args`.
fn node(kind: &str, args: Value) -> Value {
    Value::Obj(vec![
        ("args".to_owned(), args),
        ("kind".to_owned(), Value::Str(kind.to_owned())),
    ])
}

/// `PutSticker` and `PutStickers` with the arguments `a` on objects already picked out (CR 123.3); the pick itself is
/// `lanes::pick_set`'s. `None` for any other operation.
pub(super) fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let kinds = match k {
        "PutSticker" => put_one(a),
        "PutStickers" => put_some(a),
        _ => return None,
    };
    let of = |k: &str| a.get(k).unwrap_or(&Value::Null);
    Some(kinds.and_then(|kinds| {
        Ok(Effect::PutSticker(PutSticker {
            who: super::filter::player_ref(by(of("actor")))?,
            on: super::filter::set(of("objects"))?,
            kinds,
        }))
    }))
}

/// The one player who puts a sticker.
pub(super) fn by(actor: &Value) -> &Value {
    if kind(actor) == Some("One") {
        args(actor)
    } else {
        actor
    }
}

/// Every kind of sticker (CR 123.1).
const EVERY: u8 = 0b1111;

/// The kinds of "a sticker" or "a name sticker".
fn put_one(a: &Value) -> Result<u8, Refusal> {
    check_keys(a, &["actor", "name_only", "objects"]).map_err(|_| shape("sticker"))?;
    match a.get("name_only") {
        Some(Value::Bool(name)) => Ok(if *name { 1 } else { EVERY }),
        _ => Err(shape("sticker")),
    }
}

/// The kinds of "a [kind] sticker"; more than one sticker, and one free of its ticket cost, are refused.
fn put_some(a: &Value) -> Result<u8, Refusal> {
    let known = [
        "actor",
        "amount",
        "any_number",
        "kind",
        "objects",
        "ticket_cost",
    ];
    check_keys(a, &known).map_err(|_| shape("sticker"))?;
    let one =
        super::null(a.get("amount")) && matches!(a.get("any_number"), Some(Value::Bool(false)));
    if !one {
        return Err(shape("sticker amount"));
    }
    if !super::null(a.get("ticket_cost")) {
        return Err(shape("sticker ticket cost"));
    }
    match a.get("kind") {
        None | Some(Value::Null) => Ok(EVERY),
        Some(k) => one_kind(k).ok_or_else(|| shape("sticker kind")),
    }
}

/// The bit of the kind of sticker named `k`.
fn one_kind(k: &Value) -> Option<u8> {
    let names = ["Name", "Art", "Ability", "PowerToughness"];
    names
        .iter()
        .position(|n| k.str() == Some(n))
        .map(|i| 1 << i)
}

/// The kinds of the state "has a sticker" or "has a [kind] sticker" (CR 123.4); `None` for any other state.
pub(super) fn state(a: &Value) -> Option<Filter> {
    let kinds = match a.str() {
        Some("HasSticker") => Some(EVERY),
        _ => a.get("Sticker").and_then(one_kind),
    };
    kinds.map(Filter::Stickered)
}

/// `GetTickets { amount }` by `actor` (CR 107.17): ticket counters on that player.
pub(super) fn tickets(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    check_keys(x, &["amount"]).map_err(|_| shape("tickets"))?;
    Ok(vec![Effect::PutPlayerCounters {
        players: super::filter::player_set(actor)?,
        counter: Counter::Ticket,
        count: super::filter::number(x.get("amount").unwrap_or(&Value::Null))?,
    }])
}
