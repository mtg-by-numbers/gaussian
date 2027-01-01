//! `gx-compile::count::amount`: a static size that is no count of permanents (CR 604.3, 613.4c) as
//! one word of [`gx_prog::count::amount`]: life totals, the cards in opponents' hands, the players,
//! a party and the cards exiled with the source.
//!
//! `None` for every other number: the caller goes on to its next form, and refuses by name in the
//! end. A set with a test the word has no room for is `None` too.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), "Algorithms", counted parts.

use crate::filter::Subtypes;
use crate::routine::linked::{face_link, picked};
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::cda::CdaChange;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::players::{Seats, Who};
use gx_ir::value::{Cmp, Value};
use gx_prog::count::{
    COUNT_OPPONENTS, amount, amount_linked, amount_of, amount_word, of_it, sharing_word,
};
use gx_prog::filter::host_ref::share;

/// The count word of `v`, if it is one of the amounts. One of the cards exiled with the source is
/// one only on a face whose exiles write that link (CR 607.2a): elsewhere it would be 0 for ever.
pub(super) fn word(v: &Value, st: &Subtypes) -> Option<u64> {
    read(v, st)
        .or_else(|| on_host(v, st))
        .filter(|&w| !amount_linked(amount_of(w)) || face_link().is_some())
}

/// [`word`], wherever the number stands.
fn read(v: &Value, st: &Subtypes) -> Option<u64> {
    const OPPONENTS: PlayerSet = PlayerSet::Opponents(PlayerRef::You);
    let e = match v {
        Value::Count(s) => return hands(s).or_else(|| cards(s, None)).or_else(|| sharing(s)),
        Value::Expr(e) => &**e,
        _ => return None,
    };
    let of = |what| Some(amount_word(what, 0));
    match e {
        Expr::Life(PlayerRef::You) => of(amount::LIFE),
        // CR 106.4: "for each unspent mana you have".
        Expr::Unspent(PlayerRef::You) => Some(amount_word(amount::OF_IT, of_it::UNSPENT)),
        // CR 119.1: "20 minus the highest life total among players".
        Expr::Sub(Value::Fixed(n), Value::Expr(x))
            if **x == Expr::AmongPlayers(true, Measure::Life, PlayerSet::All) =>
        {
            Some(amount_word(amount::LESS_MOST_LIFE, u8::try_from(*n).ok()?))
        }
        Expr::AmongPlayers(true, Measure::Count(f), OPPONENTS) if any_in_hand(f) => {
            of(amount::HAND_MOST).map(|w| w | COUNT_OPPONENTS)
        }
        Expr::Players(PlayerSet::All) => of(amount::PLAYERS),
        Expr::Players(OPPONENTS) => of(amount::PLAYERS).map(|w| w | COUNT_OPPONENTS),
        Expr::PlayersLost => Some(amount_word(amount::PLAYERS, 1)),
        // CR 104.3, 107.1a: "+10/+10 for each player who has lost the game".
        Expr::Mul(Value::Fixed(n), Value::Expr(x)) | Expr::Mul(Value::Expr(x), Value::Fixed(n))
            if **x == Expr::PlayersLost =>
        {
            let n = u8::try_from(*n).ok().filter(|&n| n != 0)?;
            Some(amount_word(amount::PLAYERS, n))
        }
        Expr::PlayersWho(who) => yards(who),
        Expr::PartySize(PlayerRef::You) => of(amount::PARTY),
        Expr::Sum(p, s) => cards(s, Some(*p)),
        // CR 122.1: "for each counter on it", of the object the static changes.
        Expr::CountersOn(k, ObjRef::Bound(_)) => {
            let id = match k {
                Some(k) => crate::routine::counter::of(*k, st).ok()?,
                None => gx_prog::filter::atom::ANY_COUNTER,
            };
            Some(amount_word(amount::COUNTERS_ON_IT, id))
        }
        // CR 202.3, 105.2: "equal to its mana value", "for each of its colors".
        Expr::Of(Prop::ManaValue, ObjRef::Bound(_)) => {
            Some(amount_word(amount::OF_IT, of_it::MANA_VALUE))
        }
        Expr::Of(Prop::ColorCount, ObjRef::Bound(_)) => {
            Some(amount_word(amount::OF_IT, of_it::COLOURS))
        }
        // CR 205.3m: "for each of its creature types, to a maximum of 10".
        Expr::Min(Value::Expr(x), Value::Fixed(10)) => match &**x {
            Expr::Distinct(ObjSet::One(ObjRef::Bound(_)), DistinctProp::CreatureTypes) => {
                Some(amount_word(amount::OF_IT, of_it::CREATURE_TYPES))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether `f` asks nothing of a card.
fn any(f: &Filter) -> bool {
    match f {
        Filter::Any | Filter::Card => true,
        Filter::AllOf(v) => v.iter().all(any),
        _ => false,
    }
}

/// Whether `f`, a measure of the player it names "you", is every card in that player's hand.
fn any_in_hand(f: &Filter) -> bool {
    let Filter::AllOf(v) = f else {
        return false;
    };
    let hand = Filter::Zone(Zone::Hand);
    let own = Filter::Owner(Relation::You);
    v.contains(&hand) && v.iter().all(|x| any(x) || *x == hand || *x == own)
}

/// The cards in all the opponents' hands (CR 402.1).
fn hands(s: &ObjSet) -> Option<u64> {
    match s {
        ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::Opponents(PlayerRef::You)),
            filter,
        } if any(filter) => Some(amount_word(amount::HANDS, 0) | COUNT_OPPONENTS),
        _ => None,
    }
}

/// The tests of a set of permanents, whoever controls them; `None` for another set.
fn permanents(s: &ObjSet) -> Option<Vec<&Filter>> {
    fn atoms(f: &Filter) -> Vec<&Filter> {
        match f {
            Filter::AllOf(v) => v.iter().flat_map(atoms).collect(),
            Filter::Any | Filter::Permanent => Vec::new(),
            f => vec![f],
        }
    }
    match s {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => Some(atoms(filter)),
        _ => None,
    }
}

/// The other creatures, all of them or yours, that have a property in common with the object the
/// static changes (CR 109.3, 201.2a, 205.3m).
fn sharing(s: &ObjSet) -> Option<u64> {
    let (mut creature, mut other, mut yours, mut property) = (false, false, false, None);
    for f in permanents(s)? {
        let seen = match f {
            Filter::Type(CardType::Creature) => &mut creature,
            Filter::Controller(Relation::You) => &mut yours,
            Filter::Not(x) if matches!(**x, Filter::SameObject(ObjRef::Bound(_))) => &mut other,
            f => {
                let (p, ObjRef::Bound(_)) = crate::filter::property_of(f)? else {
                    return None;
                };
                // No reader of two objects tells a kindred object's type apart (CR 110.4).
                if p == share::PERMANENT_TYPE {
                    return None;
                }
                if property.replace(p).is_some() {
                    return None;
                }
                continue;
            }
        };
        if core::mem::replace(seen, true) {
            return None;
        }
    }
    (creature && other).then_some(())?;
    property.map(|p| sharing_word(p, yours))
}

/// What is attached to the source's host, of one subtype or of either of two (CR 301.5, 303.4).
fn on_host(v: &Value, st: &Subtypes) -> Option<u64> {
    let Value::Count(s) = v else {
        return None;
    };
    let host = |f: &Filter| *f == Filter::AttachedTo(ObjRef::AttachedToSource);
    let tests = permanents(s)?;
    let kinds = match tests.as_slice() {
        [a, b] if host(b) => a,
        [a, b] if host(a) => b,
        _ => return None,
    };
    let id = |f: &Filter| match f {
        Filter::Subtype(name) => st.id(name).ok(),
        _ => None,
    };
    let (one, two) = match kinds {
        Filter::AnyOf(v) => match v.as_slice() {
            [a, b] => (id(a)?, id(b)?),
            _ => return None,
        },
        f => (id(f)?, 0),
    };
    let ids = u64::from(one) << 32 | u64::from(two) << 48;
    Some(amount_word(amount::ON_HOST, 0) | ids)
}

/// The players with at least so many cards in their graveyard (CR 404.1).
fn yards(who: &Who) -> Option<u64> {
    let Cond::Compare(Value::Count(s), Cmp::Ge, Value::Fixed(n)) = &who.cond else {
        return None;
    };
    let ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::Bound(b))),
        filter,
    } = &**s
    else {
        return None;
    };
    if *b != who.binding || !any(filter) {
        return None;
    }
    let w = amount_word(amount::YARDS, u8::try_from(*n).ok()?);
    Some(match who.seats {
        // Who comes first is nothing to a number.
        Seats::All | Seats::AllFromYou | Seats::Voters => w,
        Seats::Opponents | Seats::OpponentsFromYou => w | COUNT_OPPONENTS,
    })
}

/// The cards exiled with the source (CR 607.2a), or their power or toughness together: of all of
/// them, or of the creature cards alone.
fn cards(s: &ObjSet, of: Option<Prop>) -> Option<u64> {
    let (link, rest) = picked(s)?;
    let creatures = rest == Filter::Type(CardType::Creature);
    if !creatures && !any(&rest) {
        return None;
    }
    let what = match (of, creatures) {
        (None, false) => amount::LINKED,
        (Some(Prop::Power), false) => amount::LINKED_POWER,
        (Some(Prop::Toughness), false) => amount::LINKED_TOUGHNESS,
        (Some(Prop::Power), true) => amount::LINKED_CREATURE_POWER,
        (Some(Prop::Toughness), true) => amount::LINKED_CREATURE_TOUGHNESS,
        _ => return None,
    };
    Some(amount_word(what, link))
}

/// The link a size of a static reads, if it is about the cards exiled with the source (CR 607.2a).
fn link(v: &Value, st: &Subtypes) -> Option<u8> {
    let v = match v {
        Value::Expr(e) => match &**e {
            Expr::Mul(Value::Fixed(_), x)
            | Expr::Mul(x, Value::Fixed(_))
            | Expr::Add(Value::Fixed(_), x)
            | Expr::Add(x, Value::Fixed(_)) => return link(x, st),
            _ => v,
        },
        _ => v,
    };
    let w = read(v, st)?;
    amount_linked(amount_of(w)).then_some(w as u8)
}

/// The link a change of a static reads for a size, one side's or both (CR 607.2a, 604.3a).
pub(crate) fn link_of(c: &Change, st: &Subtypes) -> Option<u8> {
    match c {
        Change::PumpExpr { power, toughness } => link(power, st).or_else(|| link(toughness, st)),
        Change::Cda(x) => match &x.change {
            CdaChange::SetBasePtCount(v)
            | CdaChange::SetPowerCount(v)
            | CdaChange::SetToughnessCount(v) => link(v, st),
            _ => None,
        },
        _ => None,
    }
}
