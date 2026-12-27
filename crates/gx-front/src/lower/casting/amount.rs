//! `gx-front::lower::casting::amount`: one entry of a cost reduction, "costs
//! `{N}` less", for the spell's own (`ReduceCost`) and a static's (`Reduce`)
//! alike (CR 601.2f, 118.7): its colour, a constant, and the number the constant
//! is taken for each of, read by `lower::filter::number` and by nothing else.
//!
//! The number is worked out as the total cost is determined (CR 601.2f). Which
//! numbers a cost can hold is the compiler's to say; [`own`] only picks the
//! rule that names one the packed cost records know by itself.

use crate::json::Value;
use crate::lower::filter::{colour, number};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::{Expr, History};
use gx_ir::casting::{Casting, Pips};
use gx_ir::effect::Mana;
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::value::Value as Num;

/// The mana of a colour.
pub(in crate::lower) fn mana_of(c: Colour) -> Mana {
    match c {
        Colour::W => Mana::W,
        Colour::U => Mana::U,
        Colour::B => Mana::B,
        Colour::R => Mana::R,
        Colour::G => Mana::G,
    }
}

/// One entry of a reduction.
pub(in crate::lower) struct Less {
    /// The colour it takes, `None` for generic.
    pub colour: Option<Mana>,
    /// How much mana, once or for each of `count`.
    pub each: u8,
    /// The number `each` is taken for each of; `None` for a constant reduction.
    pub count: Option<Num>,
}

/// The entry `r`, its number read by `read`: a constant factor from 1 to 255 of
/// that number is `each`.
pub(in crate::lower) fn less(
    r: &Value,
    read: fn(&Value) -> Result<Num, Refusal>,
) -> Result<Less, Refusal> {
    let colour = match r.get("color").and_then(Value::str) {
        None => None,
        Some(c) => Some(mana_of(colour(c).ok_or_else(|| shape("cost colour"))?)),
    };
    let once = |n: i32| u8::try_from(n).map_err(|_| shape("cost amount"));
    let (each, count) = match read(r.get("amount").unwrap_or(&Value::Null))? {
        Num::Fixed(n) => (once(n)?, None),
        Num::Expr(e) => match *e {
            Expr::Mul(Num::Fixed(k @ 1..=255), n) | Expr::Mul(n, Num::Fixed(k @ 1..=255)) => {
                (once(k)?, Some(n))
            }
            e => (1, Some(Num::Expr(Box::new(e)))),
        },
        n => (1, Some(n)),
    };
    Ok(Less {
        colour,
        each,
        count,
    })
}

/// "This spell costs `{N}` less": constants (a colour spills into generic, CR
/// 118.7c), or one entry counted by a number.
pub(super) fn own(v: &Value) -> Result<Casting, Refusal> {
    let entries = v.arr().ok_or_else(|| shape("cost amount"))?;
    let mut pips: Pips = Vec::with_capacity(entries.len());
    for r in entries {
        let l = less(r, own_number)?;
        match l.count {
            None => pips.push((l.colour, l.each)),
            Some(n) if entries.len() == 1 => return counted(l.colour, l.each, n),
            Some(_) => return Err(shape("cost amounts")),
        }
    }
    Ok(Casting::ReduceSelf(pips))
}

/// `each` mana of `colour` less for each of `n`.
fn counted(colour: Option<Mana>, each: u8, n: Num) -> Result<Casting, Refusal> {
    let opponents = PlayerSet::Opponents(PlayerRef::You);
    if matches!(&n, Num::Expr(e) if matches!(&**e, Expr::Players(p) if *p == opponents)) {
        return Ok(Casting::ReducePerOpponent(vec![(colour, each)]));
    }
    if colour.is_some() {
        return Err(shape("counted cost colour"));
    }
    if each != 1 {
        let n = Expr::Mul(Num::Fixed(i32::from(each)), n);
        return Ok(Casting::ReduceByValue(Num::Expr(Box::new(n))));
    }
    Ok(match n {
        Num::Count(set) if matches!(*set, ObjSet::Zone { .. }) => Casting::ReduceByCount(set),
        n => match your_power(&n) {
            Some(t) => Casting::ReduceByPower(t),
            None => Casting::ReduceByValue(n),
        },
    })
}

/// The card type `t` when `n` is the total power of the permanents of type `t`
/// you control.
fn your_power(n: &Num) -> Option<CardType> {
    let Num::Expr(e) = n else { return None };
    let Expr::Sum(
        Prop::Power,
        ObjSet::Zone {
            zone,
            players,
            filter,
        },
    ) = &**e
    else {
        return None;
    };
    let mut said = Vec::new();
    clauses(filter, &mut said);
    match (zone, players, said.as_slice()) {
        (
            Zone::Battlefield,
            None,
            [Filter::Type(t), Filter::Controller(Relation::You)]
            | [Filter::Controller(Relation::You), Filter::Type(t)],
        ) => Some(*t),
        _ => None,
    }
}

/// The clauses of `f`, nested `AllOf`s opened, without "a permanent".
fn clauses<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
    match f {
        Filter::AllOf(xs) => xs.iter().for_each(|x| clauses(x, out)),
        Filter::Permanent => {}
        x => out.push(x),
    }
}

/// The number of a spell's own reduction: the one reader's, but for the spells
/// cast this turn other than this one, which it alone can count.
fn own_number(v: &Value) -> Result<Num, Refusal> {
    match kind(v) {
        Some("Multiply") => match args(v).arr() {
            Some([l, r]) => Ok(Num::Expr(Box::new(Expr::Mul(
                own_number(l)?,
                own_number(r)?,
            )))),
            _ => number(v),
        },
        _ => other_spells_cast(v).map_or_else(|| number(v), Ok),
    }
}

/// A this-turn spell-cast count excluding the source spell itself
/// (`Not(SameObject(Source))`), valid inside `ReduceCost` because determining
/// total cost (CR 601.2f) precedes casting commitment (CR 601.2i) and any
/// earlier cast of the same card was a distinct object (CR 400.7).
fn other_spells_cast(v: &Value) -> Option<Num> {
    if kind(v) != Some("EventHistory") {
        return None;
    }
    let h = args(v);
    if h.get("measure").and_then(Value::str) != Some("Occurrences")
        || h.get("window").and_then(Value::str) != Some("ThisTurn")
    {
        return None;
    }
    let s = h.get("event")?.get("Spell")?;
    if s.get("event").and_then(Value::str) != Some("Cast") {
        return None;
    }
    let sp = s.get("spells")?;
    if kind(sp) != Some("Not")
        || kind(args(sp)) != Some("SameObject")
        || kind(args(args(sp))) != Some("Source")
    {
        return None;
    }
    let who = match crate::lower::filter::player_set(s.get("players")?).ok()? {
        p @ (PlayerSet::All | PlayerSet::One(PlayerRef::You)) => p,
        _ => return None,
    };
    Some(Num::Expr(Box::new(Expr::TurnHistory(
        who,
        History::SpellsCast,
    ))))
}
