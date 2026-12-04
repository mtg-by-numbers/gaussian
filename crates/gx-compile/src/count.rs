//! `gx-compile::count`: the `arg` of a counted P/T part (CR 604.3, 613.4a,
//! 613.4c), the number a layer-7a or layer-7c part multiplies.
//!
//! One `u64` says what the layer walk counts, read by
//! `gx_view::ce::part::Op::SetPtCount` and `Op::ModPtCount`:
//!
//! | Bits | Meaning |
//! |---|---|
//! | 0..16 | card types; 0 any; a count matches an object with any of them (CR 205.2a) |
//! | 16..18 | relation: 0 any, 1 you, 2 an opponent (`REL_YOU`, `REL_OPPONENT`) |
//! | 18 | `COUNT_HAND`: the cards in the ability controller's hand (CR 402.1) |
//! | 19 | `COUNT_YARD`: cards in graveyards, not battlefield permanents (CR 404.1) |
//! | 20 | `COUNT_PLUS_YARD`: battlefield permanents and graveyard cards (CR 107.1a) |
//! | 21 | `COUNT_CMDR_MV`: the greatest mana value among the controller's commanders in the command zone or on the battlefield (CR 202.3, 903.3) |
//! | 32..48 | a subtype id (0 none, CR 205.3) |
//!
//! The relation is the counted object's controller's relation to the effect's
//! controller on the battlefield (CR 109.5), and its owner's when the count
//! reads graveyards (CR 604.3). A count of any other shape is `None`, and each
//! caller keeps its own refusal kind (`engine:cda count`, `engine:static
//! amount`).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes, type_bit};
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::value::Value;

/// Bit 18: count the cards in the ability controller's hand
/// (`gx_view::ce::part::COUNT_HAND`).
pub const COUNT_HAND: u64 = 1 << 18;

/// Bit 19: count cards in graveyards instead of battlefield permanents
/// (`gx_view::ce::part::COUNT_YARD`, CR 404.1).
pub const COUNT_YARD: u64 = 1 << 19;

/// Bit 20: count battlefield permanents and also graveyard cards
/// (`gx_view::ce::part::COUNT_PLUS_YARD`, CR 107.1a).
pub const COUNT_PLUS_YARD: u64 = 1 << 20;

/// Bit 21: the greatest mana value among the effect controller's commanders
/// in the command zone and on the battlefield (`gx_view::ce::part::COUNT_CMDR_MV`, CR 202.3,
/// 903.3), read as a layer-7c pump.
pub const COUNT_CMDR_MV: u64 = 1 << 21;

/// Bits 16..18: the counted objects are the effect controller's (CR 109.5).
pub const REL_YOU: u64 = 1 << 16;

/// Bits 16..18: the counted objects are an opponent's.
pub const REL_OPPONENT: u64 = 2 << 16;

const ATOM: &str = "engine:cda count";

/// One counted zone, as it is read: which zone, and the types, relation and
/// subtype a count of it matches.
#[derive(Clone, Copy)]
struct ZoneCount {
    zone: Zone,
    types: u16,
    rel: u64,
    subtype: u16,
}

/// The `arg` of a counted P/T part over number `v` (CR 604.3, 613.4a,
/// 613.4c): one zone's count, or a battlefield count added to a graveyard
/// count of the same quality (CR 107.1a). `None` for a count of any other
/// shape.
pub fn arg(v: &Value, st: &Subtypes) -> Option<u64> {
    match v {
        Value::Count(set) => single(set, st),
        // CR 107.1a: two counts add. A sum of one battlefield count and one
        // graveyard count is one quality counted in both zones.
        Value::Expr(e) => match &**e {
            Expr::Add(a, b) => match (a, b) {
                (Value::Count(a), Value::Count(b)) => sum(zone_of(a, st)?, zone_of(b, st)?),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// The `arg` of a static pump whose two sides are the one count `power`
/// (CR 613.4c): the part adds `n` to power and to toughness. The greatest
/// mana value among the controller's commanders is the other amount this
/// reads (CR 202.3, 903.3). `None` for unequal sides, or an amount that is
/// neither a count nor that maximum.
pub fn pump(power: &Value, toughness: &Value, st: &Subtypes) -> Option<u64> {
    if power != toughness {
        return None;
    }
    arg(power, st).or_else(|| commander_mv(power))
}

/// The `arg` of the greatest mana value among the effect controller's
/// commanders in the command zone and on the battlefield (CR 202.3, 903.3),
/// when `v` is exactly `Expr::Most(ManaValue, Union[command, battlefield])`
/// and each arm is "a commander you own". Any other set, property or
/// aggregation is `None`.
fn commander_mv(v: &Value) -> Option<u64> {
    let Value::Expr(e) = v else {
        return None;
    };
    let Expr::Most(Prop::ManaValue, ObjSet::Union(arms)) = &**e else {
        return None;
    };
    let [a, b] = arms.as_slice() else {
        return None;
    };
    let (za, zb) = (commander_zone(a)?, commander_zone(b)?);
    ((za == Zone::Command && zb == Zone::Battlefield)
        || (za == Zone::Battlefield && zb == Zone::Command))
        .then_some(COUNT_CMDR_MV)
}

/// The zone a commander set names: a command-zone or battlefield set, over
/// every player's objects, whose filter is "a commander you own" and the
/// zone's card or permanent kind (CR 903.3).
fn commander_zone(s: &ObjSet) -> Option<Zone> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return None;
    };
    if players.is_some() || !matches!(zone, Zone::Command | Zone::Battlefield) {
        return None;
    }
    let mut has = (false, false);
    if !commander_filter(filter, &mut has) || has != (true, true) {
        return None;
    }
    Some(*zone)
}

/// Folds one conjunction of a commander set's filter into "is a commander"
/// and "is owned by the effect controller"; `Card` and `Permanent` name the
/// zone's object kind and carry no further test.
fn commander_filter(f: &Filter, has: &mut (bool, bool)) -> bool {
    match f {
        Filter::AllOf(v) => v.iter().all(|x| commander_filter(x, has)),
        Filter::Commander => {
            has.0 = true;
            true
        }
        Filter::Owner(Relation::You) => {
            has.1 = true;
            true
        }
        Filter::Card | Filter::Permanent => true,
        _ => false,
    }
}

/// The `arg` of a characteristic-defining counted size (CR 604.3a, 613.4a):
/// [`arg`], a count of graveyards alone included ("the number of creature
/// cards in all graveyards"), which the layer walk reads in every zone the
/// creature is in (CR 604.3).
pub fn size_arg(v: &Value, st: &Subtypes) -> Option<u64> {
    arg(v, st)
}

/// One count of one zone.
fn single(set: &ObjSet, st: &Subtypes) -> Option<u64> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = set
    else {
        return None;
    };
    if *zone == Zone::Hand {
        // CR 402.1: the cards in the ability controller's hand, counted by
        // the zone's length, so no card type or subtype is read.
        return (matches!(players, Some(PlayerSet::One(PlayerRef::You)))
            && matches!(filter, Filter::Any | Filter::Card))
        .then_some(COUNT_HAND);
    }
    zone_of(set, st).map(pack)
}

/// The zone, types, relation and subtype of one counted set.
fn zone_of(set: &ObjSet, st: &Subtypes) -> Option<ZoneCount> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = set
    else {
        return None;
    };
    let (mut types, mut subtype) = (0u16, 0u16);
    let mut rel = 0u64;
    walk(filter, &mut types, &mut rel, &mut subtype, st).ok()?;
    match zone {
        // CR 611.3a: a battlefield count is the battlefield's, and its "you
        // control" or "an opponent controls" clause is its relation.
        Zone::Battlefield if players.is_none() => Some(ZoneCount {
            zone: *zone,
            types,
            rel,
            subtype,
        }),
        // CR 404.1, 604.3: a graveyard count reads the graveyards it names,
        // and theirs is an owner relation, never a control clause.
        Zone::Graveyard if rel == 0 => Some(ZoneCount {
            zone: *zone,
            types,
            rel: owner_rel(players)?,
            subtype,
        }),
        _ => None,
    }
}

/// The one quality of [`sum`]'s two arms, as a `COUNT_PLUS_YARD` count.
fn sum(a: ZoneCount, b: ZoneCount) -> Option<u64> {
    let (field, yard) = match (a.zone, b.zone) {
        (Zone::Battlefield, Zone::Graveyard) => (a, b),
        (Zone::Graveyard, Zone::Battlefield) => (b, a),
        _ => return None,
    };
    // The walk reads one type mask, one subtype and one relation for both
    // zones, so the two arms must name the same.
    (field.types == yard.types && field.subtype == yard.subtype && field.rel == yard.rel).then(
        || {
            pack(ZoneCount {
                zone: Zone::Battlefield,
                ..field
            }) | COUNT_PLUS_YARD
        },
    )
}

/// The relation bits of a graveyard set's players clause (CR 102.3, 404.1).
fn owner_rel(players: &Option<PlayerSet>) -> Option<u64> {
    match players {
        None | Some(PlayerSet::All) => Some(0),
        Some(PlayerSet::One(PlayerRef::You)) => Some(REL_YOU),
        Some(PlayerSet::Opponents(PlayerRef::You)) => Some(REL_OPPONENT),
        _ => None,
    }
}

/// One zone count packed into the `arg`.
fn pack(c: ZoneCount) -> u64 {
    let yard = if c.zone == Zone::Graveyard {
        COUNT_YARD
    } else {
        0
    };
    u64::from(c.types) | c.rel | (u64::from(c.subtype) << 32) | yard
}

/// Folds one conjunct of a counted set's filter into the type mask, the
/// relation and the subtype id. `Permanent`, `Card` and `Any` carry no bit
/// (the set's zone says what the object is, CR 404.1); anything else the walk
/// cannot test refuses the count.
fn walk(
    f: &Filter,
    types: &mut u16,
    rel: &mut u64,
    subtype: &mut u16,
    st: &Subtypes,
) -> Result<(), Refusal> {
    match f {
        Filter::Any | Filter::Permanent => Ok(()),
        // "Card" names a kind, not a card type: the set's zone says whether
        // the counted objects are cards or permanents (CR 404.1).
        Filter::Card => Ok(()),
        Filter::AllOf(v) => v.iter().try_for_each(|x| walk(x, types, rel, subtype, st)),
        Filter::AnyOf(v) => any_of(v, types),
        Filter::Type(t) => {
            let bit = 1u16 << type_bit(*t);
            if *types != 0 && *types != bit {
                return Err(ATOM.into());
            }
            *types = bit;
            Ok(())
        }
        Filter::Subtype(name) => {
            let id = st.id(name)?;
            if *subtype != 0 && *subtype != id {
                return Err(ATOM.into());
            }
            *subtype = id;
            Ok(())
        }
        Filter::Controller(r) => {
            let code = match r {
                Relation::You => REL_YOU,
                Relation::Opponent => REL_OPPONENT,
                Relation::TargetPlayer(_) => return Err("engine:target player not built".into()),
            };
            if *rel != 0 && *rel != code {
                return Err(ATOM.into());
            }
            *rel = code;
            Ok(())
        }
        _ => Err(ATOM.into()),
    }
}

/// A set of card types under `AnyOf`: a counted object matches any of them,
/// which one mask holds (CR 205.2a). It refuses beside another type atom,
/// whose "and" one mask cannot carry.
fn any_of(v: &[Filter], types: &mut u16) -> Result<(), Refusal> {
    if *types != 0 || v.is_empty() {
        return Err(ATOM.into());
    }
    for x in v {
        let Filter::Type(t) = x else {
            return Err(ATOM.into());
        };
        *types |= 1u16 << type_bit(*t);
    }
    Ok(())
}
