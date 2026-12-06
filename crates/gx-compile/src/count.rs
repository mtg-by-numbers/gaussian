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
//! | 21 | `COUNT_CMDR_MV`: the greatest mana value among the controller's commanders in whatever zone they are (CR 202.3, 903.3, 903.3e) |
//! | 23 | `COUNT_UNTAPPED`: the counted objects are untapped (CR 110.5) |
//! | 24 | `COUNT_OTHER_SOURCE`: the count excludes the effect's source (CR 611.3a) |
//! | 25 | `COUNT_OTHER_ATTACHED`: the count excludes the object the source is attached to (CR 301.5f, 303.4m) |
//! | 26..32 | a keyword bit index + 1 the counted objects must have (0 none, CR 702) |
//! | 32..48 | a subtype id (0 none, CR 205.3) |
//! | 48..64 | card types the counted object must have none of (0 none, "noncreature") |
//!
//! The relation is the counted object's controller's relation to the effect's
//! controller on the battlefield (CR 109.5), and its owner's when the count
//! reads graveyards (CR 604.3). A count of any other shape is `None`, and each
//! caller keeps its own refusal kind (`engine:cda count`, `engine:static
//! amount`). The "other" bits compare a slot, so the walk reads them against
//! the entry's own source and host, not against the counted set.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes, type_bit};
use crate::layout::keyword_bit;
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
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
/// in whatever zone they are (`gx_view::ce::part::COUNT_CMDR_MV`, CR 202.3, 903.3, 903.3e),
/// read as a layer-7c pump.
pub const COUNT_CMDR_MV: u64 = 1 << 21;

/// Bits 16..18: the counted objects are the effect controller's (CR 109.5).
pub const REL_YOU: u64 = 1 << 16;

/// Bits 16..18: the counted objects are an opponent's.
pub const REL_OPPONENT: u64 = 2 << 16;

/// Bits 16..18 under [`COUNT_HAND`]: whose hand is counted. 0 is the effect
/// controller's, as every hand count before it was; this bit is the hand of
/// the controller of the object the source is attached to (CR 301.5f, 303.4m,
/// "the number of cards in its controller's hand"). The bits carry no other
/// meaning under [`COUNT_HAND`].
pub const COUNT_HAND_HOST: u64 = 1 << 16;

/// Bit 23: the counted objects are untapped (CR 110.5, "each untapped
/// permanent your opponents control").
pub const COUNT_UNTAPPED: u64 = 1 << 23;

/// Bit 24: the count excludes the effect's source ("each other creature";
/// CR 611.3a, 109.2).
pub const COUNT_OTHER_SOURCE: u64 = 1 << 24;

/// Bit 25: the count excludes the object the source is attached to
/// ("each other creature you control" on an Aura; CR 301.5f, 303.4m).
pub const COUNT_OTHER_ATTACHED: u64 = 1 << 25;

/// Bits 26..32: a keyword bit index + 1 the counted objects must have, 0
/// none (CR 702, "each creature you control with flying").
pub const COUNT_KEYWORD_SHIFT: u32 = 26;

/// Bits 48..64: card types the counted object must have none of, 0 none
/// (CR 205.2, "each noncreature, nonland card").
pub const COUNT_TYPES_NOT_SHIFT: u32 = 48;

/// The `COUNT_OTHER_*` code of a count that excludes the object the source is
/// attached to, in [`ZoneCount::other`].
const OTHER_ATTACHED: u8 = 2;

const ATOM: &str = "engine:cda count";

/// One counted zone, as it is read: which zone, and the types, relation and
/// subtype a count of it matches, plus the tests past them.
#[derive(Clone, Copy, Default)]
struct ZoneCount {
    zone: Option<Zone>,
    types: u16,
    not_types: u16,
    keyword: u8,
    untapped: bool,
    /// 0 none, 1 the source, 2 the object the source is attached to.
    other: u8,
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

/// The refusal of a count [`arg`] cannot pack: the shape the count reads that
/// no count code carries, by name, else the general `engine:cda count`. A
/// colour is not a code (CR 105.1, 604.3a), nor is the colour a permanent
/// chose as it entered (CR 607.2), nor is every player's hand (CR 402.1).
pub fn refusal(v: &Value) -> Refusal {
    let mut sets = Vec::new();
    match v {
        Value::Count(s) => sets.push(&**s),
        Value::Expr(e) => {
            if let Expr::Add(Value::Count(a), Value::Count(b)) = &**e {
                sets.extend([&**a, &**b]);
            }
        }
        _ => {}
    }
    for s in sets {
        let ObjSet::Zone {
            zone,
            players,
            filter,
        } = s
        else {
            continue;
        };
        if *zone == Zone::Hand && matches!(players, Some(PlayerSet::All)) {
            return "engine:cda count all hands".into();
        }
        if reads(filter, &|f| matches!(f, Filter::ChosenColour)) {
            return "engine:cda count chosen colour".into();
        }
        if reads(filter, &|f| {
            matches!(
                f,
                Filter::Colour(_) | Filter::Colourless | Filter::Multicoloured
            )
        }) {
            return "engine:cda count colour".into();
        }
    }
    ATOM.into()
}

/// Whether `f`, or a filter it combines, is one `is` names.
fn reads(f: &Filter, is: &dyn Fn(&Filter) -> bool) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(|x| reads(x, is)),
        Filter::Not(b) => reads(b, is),
        x => is(x),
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
/// commanders in whatever zone they are (CR 202.3, 903.3, 903.3e),
/// when `v` is exactly `Expr::Most(ManaValue, Union[command, battlefield])`
/// and each arm is "a commander you own". Any other set, property or
/// aggregation is `None`.
///
/// The union is how the parser release reads "the greatest mana value among
/// your commanders", a text that names no zone; the count therefore reads the
/// commander wherever it is (CR 903.3e). No static pump in the release names
/// the two zones in its text (CR 903.3d would then hold it to them); when the
/// release tells the two texts apart, this takes the unzoned set and the
/// zoned one gets its own bit.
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
        // the zone's length, so no card type or subtype is read. An Aura
        // counts its host's controller's hand (CR 301.5f, 303.4m).
        let whose = match players {
            Some(PlayerSet::One(PlayerRef::You)) => 0,
            Some(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource))) => {
                COUNT_HAND_HOST
            }
            _ => return None,
        };
        return (matches!(filter, Filter::Any | Filter::Card)).then_some(COUNT_HAND | whose);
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
    let mut c = ZoneCount::default();
    walk(filter, &mut c, st).ok()?;
    match zone {
        // CR 611.3a: a battlefield count is the battlefield's, and its "you
        // control" or "an opponent controls" clause is its relation.
        Zone::Battlefield if players.is_none() => Some(ZoneCount {
            zone: Some(*zone),
            ..c
        }),
        // CR 404.1, 604.3: a graveyard count reads the graveyards it names,
        // and theirs is an owner relation, never a control clause.
        Zone::Graveyard if c.rel == 0 => Some(ZoneCount {
            zone: Some(*zone),
            rel: owner_rel(players)?,
            ..c
        }),
        _ => None,
    }
}

/// The one quality of [`sum`]'s two arms, as a `COUNT_PLUS_YARD` count.
fn sum(a: ZoneCount, b: ZoneCount) -> Option<u64> {
    let (field, yard) = match (a.zone, b.zone) {
        (Some(Zone::Battlefield), Some(Zone::Graveyard)) => (a, b),
        (Some(Zone::Graveyard), Some(Zone::Battlefield)) => (b, a),
        _ => return None,
    };
    // The walk reads one type mask, one subtype and one relation for both
    // zones, so the two arms must name the same; the tests past them are
    // about one object's characteristics in either zone.
    let same = field.types == yard.types
        && field.subtype == yard.subtype
        && field.rel == yard.rel
        && field.not_types == yard.not_types
        && field.keyword == yard.keyword
        && field.untapped == yard.untapped
        && field.other == yard.other;
    same.then(|| pack(field) | COUNT_PLUS_YARD)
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
    let yard = if c.zone == Some(Zone::Graveyard) {
        COUNT_YARD
    } else {
        0
    };
    let other = match c.other {
        1 => COUNT_OTHER_SOURCE,
        OTHER_ATTACHED => COUNT_OTHER_ATTACHED,
        _ => 0,
    };
    u64::from(c.types)
        | c.rel
        | (u64::from(c.subtype) << 32)
        | (u64::from(c.keyword) << COUNT_KEYWORD_SHIFT)
        | (u64::from(c.not_types) << COUNT_TYPES_NOT_SHIFT)
        | other
        | if c.untapped { COUNT_UNTAPPED } else { 0 }
        | yard
}

/// Folds one conjunct of a counted set's filter into the type masks, the
/// relation, the subtype id and the tests past them. `Permanent`, `Card` and
/// `Any` carry no bit (the set's zone says what the object is, CR 404.1);
/// anything else the walk cannot test refuses the count.
fn walk(f: &Filter, c: &mut ZoneCount, st: &Subtypes) -> Result<(), Refusal> {
    match f {
        Filter::Any | Filter::Permanent => Ok(()),
        // "Card" names a kind, not a card type: the set's zone says whether
        // the counted objects are cards or permanents (CR 404.1).
        Filter::Card => Ok(()),
        Filter::AllOf(v) => v.iter().try_for_each(|x| walk(x, c, st)),
        Filter::AnyOf(v) => any_of(v, &mut c.types),
        Filter::Type(t) => {
            let bit = 1u16 << type_bit(*t);
            if c.types != 0 && c.types != bit {
                return Err(ATOM.into());
            }
            c.types = bit;
            Ok(())
        }
        Filter::Subtype(name) => {
            let id = st.id(name)?;
            if c.subtype != 0 && c.subtype != id {
                return Err(ATOM.into());
            }
            c.subtype = id;
            Ok(())
        }
        Filter::Keyword(k) => {
            // The `arg` carries one keyword index (+1, 0 none): a count of
            // objects with two keywords is not one it can hold (CR 702).
            let bits = keyword_bit(k.clone());
            let index = u8::try_from(bits.trailing_zeros() + 1).unwrap_or(0);
            if bits == 0 || (c.keyword != 0 && c.keyword != index) {
                return Err(ATOM.into());
            }
            c.keyword = index;
            Ok(())
        }
        Filter::Controller(r) => {
            let code = match r {
                Relation::You => REL_YOU,
                Relation::Opponent => REL_OPPONENT,
                Relation::TargetPlayer(_) => return Err("engine:target player not built".into()),
                Relation::EventSubject => return Err(crate::filter::EVENT_PLAYER_SITE.into()),
                Relation::DefendingPlayerOfSource => {
                    return Err("engine:defending player count".into());
                }
            };
            if c.rel != 0 && c.rel != code {
                return Err(ATOM.into());
            }
            c.rel = code;
            Ok(())
        }
        // "Noncreature, nonland": CR 205.2, a mask of types the counted
        // object must have none of, one word each.
        Filter::Not(b) => match &**b {
            Filter::Type(t) => {
                c.not_types |= 1u16 << type_bit(*t);
                Ok(())
            }
            // "Untapped": CR 110.5, the status bit's negation.
            Filter::Tapped => {
                c.untapped = true;
                Ok(())
            }
            // "Each other creature": the count skips the effect's source
            // (CR 611.3a, 109.2), or the object its source is attached to
            // (CR 301.5f, 303.4m).
            Filter::SameObject(ObjRef::Source) => {
                c.other = 1;
                Ok(())
            }
            Filter::SameObject(ObjRef::AttachedToSource) => {
                c.other = OTHER_ATTACHED;
                Ok(())
            }
            _ => Err(ATOM.into()),
        },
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
