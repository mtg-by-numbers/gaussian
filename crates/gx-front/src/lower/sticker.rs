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
use gx_ir::ability::{Ability, StickerKind, TriggerEvent};
use gx_ir::arith::{Expr, NameStickers};
use gx_ir::card::{Card, Stickers};
use gx_ir::change::Change;
use gx_ir::effect::{Counter, Effect, PutSticker};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::{Cmp, Value as Num};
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
    let (mut tickets, mut sizes) = ([0; 4], [[0; 2]; 2]);
    let mut abilities = Vec::new();
    for (i, s) in [first, second, small, large].into_iter().enumerate() {
        let (cost, changes) = match i {
            0 | 1 => given(s.get("Abilities").ok_or_else(bad)?)?,
            _ => {
                let (cost, both, set) = size(s.get("PowerToughness").ok_or_else(bad)?)?;
                if let Some(x) = sizes.get_mut(i - 2) {
                    *x = both;
                }
                (cost, vec![set])
            }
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
        stickers: Some(Stickers {
            names,
            tickets,
            sizes,
        }),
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
fn size(x: &Value) -> Result<(u8, [u8; 2], Change), Refusal> {
    check_keys(x, &["power", "tickets", "toughness"])?;
    let side = |k: &str| {
        let n = x.get(k).and_then(Value::int);
        n.and_then(|n| u8::try_from(n).ok().filter(|n| *n < 100))
            .ok_or_else(|| shape("power/toughness sticker"))
    };
    let both = [side("power")?, side("toughness")?];
    let as_text = |(k, n): (&str, u8)| (k.to_owned(), node("Constant", Value::Int(n.into())));
    let text = ["power", "toughness"].into_iter().zip(both).map(as_text);
    let set = super::statics::change(&node("SetBasePowerToughness", Value::Obj(text.collect())))?;
    Ok((cost(x)?, both, set))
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
            vowels: None,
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

/// The event `name`, a player's put of a sticker (CR 123.3): of any kind, or of the kind it names. A player puts one
/// only on an object they own (CR 123.3b), so whose the object is says who put it.
pub(super) fn put_event(name: &str, a: &Value) -> Result<TriggerEvent, Refusal> {
    let kind = match name {
        "PutsSticker" | "PlacesSticker" => None,
        "PutsNameSticker" => Some(StickerKind::Name),
        "PutsArtSticker" => Some(StickerKind::Art),
        "PutsAbilitySticker" => Some(StickerKind::Ability),
        _ => return Err(format!("PlayerEvent::{name}")),
    };
    let of = |k: &str| a.get(k).unwrap_or(&Value::Null);
    if super::filter::player_set(of("players"))? != PlayerSet::One(PlayerRef::You) {
        return Err(shape("player who puts a sticker"));
    }
    // CR 123.3b: the owner of an object puts the stickers on it, whoever controls it.
    let own = Filter::Owner(Relation::You);
    let on = match of("objects") {
        Value::Null => own,
        f => {
            let f = super::filter::filter(f)?;
            // CR 109.2: a type without a zone or the word "card" is that of a permanent, and a sticker can go on a
            // card in a graveyard. Wrong lowering (scenario mutant): a card of that type is heard too.
            match crate::toggle::on("sticker-on-a-card-is-heard") {
                true => Filter::AllOf(vec![f, own]),
                false => Filter::AllOf(vec![Filter::Zone(Zone::Battlefield), f, own]),
            }
        }
    };
    Ok(TriggerEvent::Stickered { kind, on })
}

/// "If it's an art sticker" of the sticker that the event of the ability put (CR 123.1).
pub(super) fn art() -> Cond {
    let kind = Num::Expr(Box::new(Expr::EventAmount));
    Cond::Compare(kind, Cmp::Eq, Num::Fixed(StickerKind::Art as i32))
}

/// The node that [`that_one`] writes: the different vowels on the sticker that the instruction with that result put.
pub(super) const VOWELS: &str = "VowelsOfSticker";

/// The bound value of those vowels. One put is read at a time ([`run`]).
const BOUND: u8 = 249;

/// The operation of `inst` when it puts a sticker, and its result.
fn puts(inst: &Value) -> Option<(&Value, i64)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = a.get("operation")?;
    let put = matches!(kind(op), Some("PutSticker" | "PutStickers"));
    put.then(|| (op, a.get("result").and_then(Value::int).unwrap_or(0)))
}

/// The results of the puts of stickers in the tree `v`.
fn results(v: &Value, out: &mut Vec<i64>) {
    out.extend(puts(v).map(|x| x.1));
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| results(x, out)),
        Value::Arr(xs) => xs.iter().for_each(|x| results(x, out)),
        _ => {}
    }
}

/// "The number of unique vowels on that sticker", read by instruction `j` of `ins`, as [`VOWELS`] of the one put of a
/// sticker before it; `None` for a number of the stickers on some object.
pub(super) fn that_one(ins: &[Value], j: usize, n: &Value) -> Result<Option<Value>, Refusal> {
    if !vowels(n) {
        return Ok(None);
    }
    // The read is in instruction `j`, whose own body can have the put beside it.
    let mut found = Vec::new();
    ins.iter().take(j + 1).for_each(|x| results(x, &mut found));
    match found[..] {
        [r] => Ok(Some(node(VOWELS, Value::Int(r)))),
        _ => Err(shape("that sticker")),
    }
}

/// Whether `n` is "the number of unique vowels on that sticker" (CR 123.6e).
fn vowels(n: &Value) -> bool {
    let a = (kind(n) == Some("Stickers")).then(|| args(n));
    a.is_some_and(|a| {
        let it = a.get("objects").unwrap_or(&Value::Null);
        a.get("measure").and_then(Value::str) == Some("UniqueVowels")
            && kind(it) == Some("Earlier")
            && args(it).get("what").and_then(Value::str) == Some("It")
    })
}

/// Whether an instruction before `j` with the result `r` puts a sticker.
pub(super) fn put_by(ins: &[Value], j: usize, r: i64) -> bool {
    ins.iter().take(j).filter_map(puts).any(|x| x.1 == r)
}

/// `v` with the vowels of "that sticker" as [`VOWELS`] of the one that result `r` put.
pub(super) fn named(v: &Value, r: i64) -> Value {
    if vowels(v) {
        crate::fields::read(v);
        return node(VOWELS, Value::Int(r));
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), named(x, r))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| named(x, r)).collect()),
        _ => v.clone(),
    }
}

/// Whether `v` reads the vowels of the sticker that result `r` put, also as what the trigger that waits for the put
/// takes along (`lanes::m1_t12`).
fn reads(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => {
            matches!(kind(v), Some(VOWELS | "Performed")) && args(v).int() == Some(r)
                || m.iter().any(|(_, x)| reads(x, r))
        }
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r)),
        _ => false,
    }
}

/// The put of a sticker at `ins[at]` whose vowels a later instruction reads: they are counted as it is put.
pub(super) fn run(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let (op, r) = puts(ins.get(at)?)?;
    if !ins.get(at + 1..)?.iter().any(|x| reads(x, r)) {
        return None;
    }
    let put = effect(kind(op)?, args(op))?.and_then(|e| match e {
        Effect::PutSticker(mut x) if matches!(x.on, ObjSet::One(_)) => {
            x.vowels = Some(BOUND);
            Ok(vec![Effect::PutSticker(x)])
        }
        _ => Err(shape("that sticker")),
    });
    Some((1, put))
}

/// A number of what is on stickers (CR 123.6, 123.8); `None` for any other number.
pub(super) fn number(v: &Value) -> Option<Result<Num, Refusal>> {
    match kind(v)? {
        VOWELS => Some(Ok(Num::Bound(BOUND))),
        "Stickers" => Some(counted(args(v)).map(|e| Num::Expr(Box::new(e)))),
        _ => None,
    }
}

/// `Stickers { measure, objects }`: of the name stickers on one object, or the total on what you control.
fn counted(a: &Value) -> Result<Expr, Refusal> {
    check_keys(a, &["measure", "objects"]).map_err(|_| shape("sticker count"))?;
    let measure = a.get("measure").unwrap_or(&Value::Null);
    let on = super::filter::set(a.get("objects").unwrap_or(&Value::Null))?;
    let yours = Filter::AllOf(vec![Filter::Permanent, Filter::Controller(Relation::You)]);
    let total = |p| match &on {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } if *filter == yours => Ok(Expr::StickerTotal(p, PlayerRef::You)),
        _ => Err(shape("sticker total")),
    };
    let what = match measure.str() {
        Some("TotalPower") => return total(Prop::Power),
        Some("TotalToughness") => return total(Prop::Toughness),
        Some("Names") => NameStickers::All,
        _ => name_measure(measure).ok_or_else(|| shape("sticker measure"))?,
    };
    match on {
        ObjSet::One(o) => Ok(Expr::NameStickers(what, o)),
        _ => Err(shape("sticker count")),
    }
}

/// The measure `Letter` of one letter, or `NamesOfLength` against a fixed number.
fn name_measure(m: &Value) -> Option<NameStickers> {
    if let Some(l) = m.get("Letter") {
        // CR 123.6d: a term that is a letter, and no other word of the text.
        let is = |k: &str, w: &str| args(l).get(k).and_then(Value::str) == Some(w);
        if kind(l) != Some("Term") || !(is("family", "Letter") && is("form", "SingleLetter")) {
            return None;
        }
        let [one] = args(l).get("operands")?.arr()? else {
            return None;
        };
        let text = (kind(one) == Some("Text")).then(|| args(one).str())??;
        let [c @ b'A'..=b'Z'] = text.as_bytes() else {
            return None;
        };
        return Some(NameStickers::Letter(*c));
    }
    let [cmp, n] = m.get("NamesOfLength")?.arr()? else {
        return None;
    };
    let n = u8::try_from(super::constant(n)?).ok()?;
    match cmp.str()? {
        "GreaterOrEqual" => Some(NameStickers::Longer(n)),
        "LessOrEqual" => Some(NameStickers::Shorter(n)),
        _ => None,
    }
}
