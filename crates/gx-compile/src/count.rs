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
//! | 16 (with 21) | `COUNT_CMDR_CASTS`: under `COUNT_CMDR_MV`, the times the controller cast a commander from the command zone this game (CR 903.8) |
//! | 0..8 (with 16, 21, not 17) | the controller's counters of this seat counter kind (CR 122.1) |
//! | 17 (with 16, 21) | `COUNT_TURN_TALLY`: under `COUNT_CMDR_CASTS`, the controller's this-turn tally whose id is in bits 0..8 (CR 500.4) |
//! | 9..13 (with 16, 21, not 17) | `COUNT_AMOUNT_SHIFT`: which other amount it is, of players, of the cards exiled with the source, of what is attached to its host, or of the object the part changes ([`amount`]), bits 0..8 its number |
//! | 9..13 = 15, 0..8 = 4 (with 16, 21) | `of_it::FILTERED`: the permanents that pass the filter beside the static ([`size_filter`]), for a battlefield set no other bit says |
//! | 9..13 = 15, 0..8 = 5 (with 16, 21) | `of_it::SHARING`: the other creatures with a property in common with the object the part changes; 32..40 the property, 40 "you control" ([`gx_prog::count::sharing_word`]) |
//! | 23 | `COUNT_UNTAPPED`: the counted objects are untapped (CR 110.5) |
//! | 24 | `COUNT_OTHER_SOURCE`: the count excludes the effect's source (CR 611.3a) |
//! | 25 | `COUNT_OTHER_ATTACHED`: the count excludes the object the source is attached to (CR 301.5f, 303.4m) |
//! | 26..32 | a keyword bit index + 1 the counted objects must have (0 none, CR 702) |
//! | 32..48 | a subtype id (0 none, CR 205.3) |
//! | 48..64 | card types the counted object must have none of (0 none, "noncreature") |
//! | 48..57 (with `ext` bit 6, `EXT_FORM`) | a second form ([`gx_prog::count::form`]): the count is divided, by the number and rounding here (CR 107.1a) |
//!
//! `ext` bit 5 (`EXT_DISTINCT_TYPES`), with `COUNT_YARD`, makes the count the
//! number of different card types among the graveyard cards (CR 205.2a); without
//! it, a static pump's count is the basic land types (`DISTINCT_LAND_TYPES`,
//! CR 305.6) or the colours (`DISTINCT_COLOURS`, CR 105.2) among the counted
//! permanents, the property in `arg` bits 26..32 (no keyword test then).
//!
//! A second word `ext` (`Part.ext`, `Operand.ext`; [`packed`] returns it beside
//! the `arg`) holds bits 0..8, the supertypes the counted object must have
//! (CR 205.4, "each basic land"; the signature's supertype byte as a mask);
//! bit 7 (`EXT_FLAGS`) says bits 8..16 hold more tests: the colour the counted
//! object has (`EXT_COLOURS`, CR 105.2), "attached to the effect's source"
//! (`EXT_ATTACHED_SOURCE`, CR 301.5), "is a token" (`EXT_TOKEN`, CR 111.1) and,
//! instead of a set of objects, the counters of one kind on the source (`EXT_COUNTERS`,
//! CR 122.1; `arg` is then that kind's id, a static pump's alone).
//! Without that bit bits 8..16 are a pump's signed multipliers.
//!
//! The relation is the counted object's controller's relation to the effect's
//! controller on the battlefield (CR 109.5), and its owner's when the count
//! reads graveyards (CR 604.3). A count of any other shape is `None`, and each
//! caller keeps its own refusal kind (`engine:cda count`, `engine:static
//! amount`). The "other" bits compare a slot, so the walk reads them against
//! the entry's own source and host, not against the counted set.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub(crate) mod amount;
mod cda;
mod chosen;
pub use cda::{size_arg, size_arg_scaled};

use crate::filter::{Refusal, Subtypes, type_bit};
use crate::layout::keyword_bit;
use crate::statics::{Op, PartRow, Scope};
use gx_ir::arith::{DistinctProp, Expr, Round};
use gx_ir::cda::CdaChange;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::statics::{StaticAbility, StaticCond};
use gx_ir::value::Value;

pub use gx_prog::count::{
    COUNT_CMDR_CASTS, COUNT_CMDR_MV, COUNT_HAND, COUNT_HAND_ALL, COUNT_HAND_HOST,
    COUNT_HOST_CREATURE, COUNT_KEYWORD_SHIFT, COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE,
    COUNT_PLUS_YARD, COUNT_TURN_TALLY, COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED, COUNT_YARD, REL_HOST,
    REL_OPPONENT, REL_YOU,
};
use gx_prog::count::{
    COUNT_DISTINCT_SHIFT, COUNT_FACE_DOWN, DISTINCT_COLOURS, DISTINCT_LAND_TYPES,
    EXT_ATTACHED_SOURCE, EXT_COLOURS_SHIFT, EXT_COUNTERS, EXT_DISTINCT_TYPES, EXT_FLAGS, EXT_FORM,
    EXT_TOKEN, SCALE_EXT, SCALE_MAX, SCALE_MIN, divided_word, filtered_word, of_it, pack_scale,
};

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
    /// The signature's supertype bits the counted object must have (`ext`).
    supers: u8,
    /// The colour bits (W, U, B, R, G) the counted object has any of.
    colours: u8,
    token: bool,
    /// Attached to the effect's source.
    attached: bool,
    untapped: bool,
    /// Face down (CR 708.2; [`COUNT_FACE_DOWN`]).
    face_down: bool,
    /// Attached to a creature (CR 301.5, 303.4; [`COUNT_HOST_CREATURE`]).
    host_creature: bool,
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
    packed(v, st).and_then(|(a, ext)| (ext == 0).then_some(a))
}

/// [`arg`] and the count's second word `ext` (`gx_prog::count::EXT_SUPERTYPES`,
/// CR 205.4: "basic", "snow"); `ext` is 0 for a count with no supertype.
pub fn packed(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    match v {
        Value::Count(set) => single(set, st),
        // CR 107.1a: two counts add. A sum of one battlefield count and one
        // graveyard count is one quality counted in both zones.
        Value::Expr(e) => match &**e {
            Expr::Add(a, b) => match (a, b) {
                (Value::Count(a), Value::Count(b)) => sum(zone_of(a, st)?, zone_of(b, st)?),
                _ => None,
            },
            // CR 205.2a, 604.3: "the number of card types among cards in
            // graveyards" is one graveyard count read by its types.
            Expr::Distinct(set, DistinctProp::CardTypes) => distinct_types(set, st),
            _ => None,
        },
        _ => None,
    }
}

/// The `(arg, ext)` of the card types among the cards of one graveyard set
/// (CR 205.2a, 404.1): [`EXT_DISTINCT_TYPES`] over the cards the set names.
/// Only a plain set of cards (no type, subtype or other test) is read.
fn distinct_types(set: &ObjSet, st: &Subtypes) -> Option<(u64, u16)> {
    let c = zone_of(set, st)?;
    let plain = ZoneCount {
        zone: c.zone,
        rel: c.rel,
        ..ZoneCount::default()
    };
    (c.zone == Some(Zone::Graveyard) && !c.face_down && pack(c) == pack(plain) && ext_of(c) == 0)
        .then(|| (pack(c), EXT_DISTINCT_TYPES))
}

/// The `(arg, ext)` of the basic land types or the colours among the
/// permanents one battlefield set names (CR 305.6, 105.2, 604.3, 613.4c: "+1/+1
/// for each basic land type among lands you control"): [`EXT_DISTINCT_TYPES`]
/// with the property in `arg` bits 26..32, where a keyword test would be, so a
/// set that tests a keyword is `None`. A static pump's, or a filter operand's: a
/// characteristic-defining size does not read it.
pub(crate) fn distinct_on_field(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    let Value::Expr(e) = v else {
        return None;
    };
    let (set, property) = match &**e {
        Expr::Distinct(s, DistinctProp::BasicLandTypes) => (s, DISTINCT_LAND_TYPES),
        Expr::Distinct(s, DistinctProp::Colours) => (s, DISTINCT_COLOURS),
        _ => return None,
    };
    let c = zone_of(set, st)?;
    (c.zone == Some(Zone::Battlefield) && c.keyword == 0 && !c.face_down).then(|| {
        (
            pack(c) | property << COUNT_DISTINCT_SHIFT,
            ext_of(c) | EXT_DISTINCT_TYPES,
        )
    })
}

/// The refusal of a count [`arg`] cannot pack: the shape the count reads that
/// no count code carries, by name, else the general `engine:cda count`. A
/// pair of colours, "colourless" and "multicoloured" are not codes (CR 105.1,
/// 604.3a), nor is the colour a permanent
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
pub(crate) fn reads(f: &Filter, is: &dyn Fn(&Filter) -> bool) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(|x| reads(x, is)),
        Filter::Not(b) => reads(b, is),
        x => is(x),
    }
}

/// Extracts `(scale, Some(inner))` from a counted pump side (or `(0, None)`
/// for `0` / `0 * inner`), accepting signed integer multipliers in `-8..=7`.
fn scaled_part(v: &Value) -> Option<(i8, Option<&Value>)> {
    match v {
        Value::Fixed(0) => Some((0, None)),
        Value::Expr(e) => match &**e {
            Expr::Mul(Value::Fixed(k), inner) | Expr::Mul(inner, Value::Fixed(k))
                if (SCALE_MIN..=SCALE_MAX).contains(k) =>
            {
                if *k == 0 {
                    Some((0, None))
                } else {
                    Some((*k as i8, Some(inner)))
                }
            }
            _ => Some((1, Some(v))),
        },
        _ => Some((1, Some(v))),
    }
}

/// One side of a counted pump: a constant plus a signed multiple of one count
/// (CR 107.1a, 613.4c: "+X/+1"). `None` past an `i16` constant.
fn pump_side(v: &Value) -> Option<(i16, i8, Option<&Value>)> {
    let sum = match v {
        Value::Fixed(k) => return Some((i16::try_from(*k).ok()?, 0, None)),
        Value::Expr(e) => match &**e {
            Expr::Add(Value::Fixed(k), x) | Expr::Add(x, Value::Fixed(k)) => Some((*k, x)),
            _ => None,
        },
        _ => None,
    };
    let (k, x) = sum.unwrap_or((0, v));
    let (times, n) = scaled_part(x)?;
    Some((i16::try_from(k).ok()?, times, n))
}

/// The layer-7c parts of a static pump whose sides read a count with signed
/// multipliers in `-8..=7`, each plus a constant (CR 107.1a, 613.4c): the
/// constants' part, when there is one, then the count's, one for both sides or one for each. The count is any a
/// characteristic-defining size packs ([`cda::size_base`]), the counters of one
/// kind or of all on the source, the controller's or the opponents' own counters of a kind, or the controller's commanders' casts or mana value.
/// `engine:static amount` for any other amount.
pub fn pump_parts(
    power: &Value,
    toughness: &Value,
    st: &Subtypes,
    scope: Scope,
) -> Result<Vec<PartRow>, Refusal> {
    let refuse = || Refusal::from("engine:static amount");
    let (fp, sp, pv) = pump_side(power).ok_or_else(refuse)?;
    let (ft, sm, tv) = pump_side(toughness).ok_or_else(refuse)?;
    let counts = match (pv, tv) {
        (Some(a), Some(b)) if a == b => vec![(a, (sp, sm))],
        // "+X/+Y": one part for each side, both in layer 7c (CR 613.4c).
        (Some(a), Some(b)) => vec![(a, (sp, 0)), (b, (0, sm))],
        (Some(a), None) | (None, Some(a)) => vec![(a, (sp, sm))],
        _ => return Err(refuse()),
    };
    let mut parts = Vec::new();
    if (fp, ft) != (0, 0) {
        parts.push(PartRow::plain(Op::ModPt { p: fp, t: ft }, scope));
    }
    for (base, scale) in counts {
        let (op, ext) = counted_op(base, scale, st).ok_or_else(refuse)?;
        parts.push(PartRow { op, scope, ext });
    }
    Ok(parts)
}

/// The filter of `v`, a number over a set of permanents, for a count by the filter beside the static
/// (`gx_prog::count::of_it::FILTERED`), and the count's word: how many they are, or their mana values
/// or counters together (CR 107.1a, 122.1, 202.3); `None` for any other number.
fn by_filter<'a>(v: &'a Value, st: &Subtypes) -> Option<(&'a Filter, u64)> {
    let (set, word) = match v {
        Value::Count(set) => (&**set, filtered_word(of_it::EACH_ONE, 0)),
        Value::Expr(e) => match &**e {
            Expr::Sum(Prop::ManaValue, set) => (set, filtered_word(of_it::EACH_MANA_VALUE, 0)),
            Expr::CountersIn(k, set) => {
                let id = k.map_or(Ok(gx_prog::filter::atom::ANY_COUNTER), |k| {
                    crate::routine::counter::of(k, st)
                });
                (set, filtered_word(of_it::EACH_COUNTERS, id.ok()?))
            }
            _ => return None,
        },
        _ => return None,
    };
    match set {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => Some((filter, word)),
        _ => None,
    }
}

/// The sizes a change gives, a pump's or a base size's.
fn sizes(c: &Change) -> Vec<&Value> {
    match c {
        Change::PumpExpr { power, toughness } => vec![power, toughness],
        Change::SetBasePtExpr { power, toughness } => power.iter().chain(toughness).collect(),
        Change::Cda(x) => match &x.change {
            CdaChange::SetBasePtCount(v)
            | CdaChange::SetPowerCount(v)
            | CdaChange::SetToughnessCount(v) => vec![v],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Adds the filters of the sets in `v` that are counted by one, wherever a multiplier, a divisor or a
/// constant stands around them.
fn counted_by_filter<'a>(v: &'a Value, st: &Subtypes, found: &mut Vec<&'a Filter>) {
    if let Some((arg, _)) = cda::size_base(v, st) {
        found.extend(by_filter(v, st).filter(|(_, w)| *w == arg).map(|(f, _)| f));
        return;
    }
    let Value::Expr(e) = v else {
        return;
    };
    if let Expr::Add(a, b) | Expr::Mul(a, b) | Expr::Div(a, b, _) = &**e {
        counted_by_filter(a, st, found);
        counted_by_filter(b, st, found);
    }
}

/// The condition of static `s` that its row needs. Beside a size that counts by a filter, "as long as
/// enchanted permanent is a creature" says nothing and leaves its place free: a permanent that is no
/// creature has no power or toughness to change (CR 208.3).
pub fn needed_cond<'a>(s: &'a StaticAbility, parts: &[PartRow]) -> Option<&'a StaticCond> {
    let sizes_only = s.scope == gx_ir::statics::Scope::Attached
        && parts.iter().all(|p| p.op.count_word().is_some());
    let filtered = |p: &PartRow| p.op.count_word().is_some_and(gx_prog::count::counts_filter);
    let creature = matches!(&s.cond, Some(StaticCond::HostMatches(f))
        if **f == Filter::Type(gx_ir::filter::CardType::Creature));
    let needless = creature && sizes_only && parts.iter().any(filtered);
    s.cond.as_ref().filter(|_| !needless)
}

/// The filter that rides beside a static of changes `changes` and parts `parts`, `None` when no part
/// counts by one. A static has one place for a filter, so a condition `cond` beside it or a second
/// count refuses `engine:static count filter place`.
pub fn size_filter(
    changes: &[Change],
    parts: &[PartRow],
    cond: u8,
    st: &Subtypes,
) -> Result<Option<gx_prog::filter::Filter>, Refusal> {
    let counts = |p: &PartRow| p.op.count_word().is_some_and(gx_prog::count::counts_filter);
    if !parts.iter().any(counts) {
        return Ok(None);
    }
    let mut found: Vec<&Filter> = Vec::new();
    for v in changes.iter().flat_map(sizes) {
        counted_by_filter(v, st, &mut found);
    }
    found.dedup();
    match found.as_slice() {
        [f] if cond == crate::statics::cond::NONE => crate::statics::size_gate(f, st).map(Some),
        _ => Err("engine:static count filter place".into()),
    }
}

/// The layer-7b parts of a static that sets base power and toughness, a side or both to a count or
/// an amount (CR 613.4b: "has base power and toughness each equal to its mana value"): one part for
/// both sides when they are one number, else one for each. The count is any [`cda::size_base`]
/// packs; `engine:static set pt expr` for any other.
pub fn set_parts(
    power: Option<&Value>,
    toughness: Option<&Value>,
    st: &Subtypes,
    scope: Scope,
) -> Result<Vec<PartRow>, Refusal> {
    let refuse = || Refusal::from("engine:static set pt expr");
    let part = |v: &Value, sides: (bool, bool)| -> Result<PartRow, Refusal> {
        if let Value::Fixed(n) = v {
            let n = i16::try_from(*n).map_err(|_| refuse())?;
            let op = if sides.0 {
                Op::SetPower(n)
            } else {
                Op::SetToughness(n)
            };
            return Ok(PartRow::plain(op, scope));
        }
        let (arg, ext) = size_arg_scaled(v, st, sides).ok_or_else(refuse)?;
        let which = u8::from(sides.0) | u8::from(sides.1) << 1;
        Ok(PartRow {
            op: Op::SetBasePtCount(arg, which),
            scope,
            ext,
        })
    };
    match (power, toughness) {
        (Some(p), Some(t)) if p == t => Ok(vec![part(p, (true, true))?]),
        _ => power
            .map(|p| part(p, (true, false)))
            .into_iter()
            .chain(toughness.map(|t| part(t, (false, true))))
            .collect(),
    }
}

/// The op and `ext` of `(p, t)` times the count `base` (CR 613.4c). The
/// multipliers and the flag tests share `ext`'s high byte, so a flagged count
/// carries its multipliers in the op ([`Op::ModPtCountBy`]).
fn counted_op(base: &Value, (p, t): (i8, i8), st: &Subtypes) -> Option<(Op, u16)> {
    let (arg, ext) = divided(base, st)
        .or_else(|| cda::size_base(base, st))
        .or_else(|| counters_on_source(base, st))
        .or_else(|| commander_casts(base).map(|a| (a, 0)))
        .or_else(|| speed(base).map(|a| (a, 0)))
        .or_else(|| {
            (p == 1 && t == 1)
                .then(|| commander_mv(base).map(|a| (a, 0)))
                .flatten()
        })?;
    let scale = pack_scale(p, t);
    if ext & EXT_FLAGS != 0 && scale & SCALE_EXT != 0 {
        return Some((Op::ModPtCountBy { arg, p, t }, ext));
    }
    Some((Op::ModPtCount(arg), ext | scale))
}

/// The `(arg, ext)` of a count divided by a number of `2..=15` (CR 107.1a: "for every seven cards
/// in your graveyard", "half the number of Forests you control, rounded up"). The divisor stands
/// where the card types a counted object must lack do, so a count with those is `None`.
fn divided(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    let Value::Expr(e) = v else {
        return None;
    };
    let Expr::Div(n, Value::Fixed(by @ 2..=15), round) = &**e else {
        return None;
    };
    let (arg, ext) = cda::size_base(n, st)?;
    let free = arg >> COUNT_TYPES_NOT_SHIFT == 0 && ext & (EXT_FORM | SCALE_EXT) == 0;
    let each = gx_prog::count::amount_each(arg);
    let up = *round == Round::Up;
    (free && !each).then(|| (divided_word(arg, *by as u8, up), ext | EXT_FORM))
}

/// The `(arg, ext)` of "the counters of one kind on the source" (CR 122.1,
/// 604.3), or of every kind: the kind's counter id, or `ANY_COUNTER`, in `arg` and
/// `EXT_COUNTERS`; and of a count of the source's name stickers (CR 123.6d), in the same form. A count of
/// another object's is `None`.
pub(crate) fn counters_on_source(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    let Value::Expr(e) = v else {
        return None;
    };
    if let Expr::NameStickers(m, ObjRef::Source) = &**e {
        let what = crate::routine::sticker::measure(*m);
        return Some((gx_prog::count::stickers_arg(what), EXT_FLAGS | EXT_COUNTERS));
    }
    let Expr::CountersOn(k, ObjRef::Source) = &**e else {
        return None;
    };
    let id = match k {
        Some(k) => crate::routine::counter::of(*k, st).ok()?,
        None => gx_prog::filter::atom::ANY_COUNTER,
    };
    Some((u64::from(id), EXT_FLAGS | EXT_COUNTERS))
}

/// The `arg` of "the times the controller cast a commander from the command
/// zone" (CR 903.8, 604.3): `COUNT_CMDR_MV` with `COUNT_CMDR_CASTS`, which makes
/// the walk read the seat's casts, not a mana value. Any other player is `None`.
fn commander_casts(v: &Value) -> Option<u64> {
    let Value::Expr(e) = v else {
        return None;
    };
    matches!(&**e, Expr::CommanderCasts(PlayerRef::You)).then_some(COUNT_CMDR_MV | COUNT_CMDR_CASTS)
}

/// The `arg` of the controller's speed (CR 702.179f, 604.3): an amount of the effect's
/// controller, tagged with the fixed property id [`gx_prog::filter::prop::SPEED`].
fn speed(v: &Value) -> Option<u64> {
    let Value::Expr(e) = v else {
        return None;
    };
    matches!(&**e, Expr::Speed(PlayerRef::You)).then(|| {
        gx_prog::count::amount_word(gx_prog::count::amount::OF_IT, gx_prog::filter::prop::SPEED)
    })
}

/// The `arg` of "the counters of one kind its controller has" (CR 122.1, 604.3): the kind's
/// seat counter id in the low byte under the commander-casts word, with `COUNT_OPPONENTS` for
/// "the counters of that kind your opponents have". Any other player is `None`.
fn seat_counters(v: &Value) -> Option<u64> {
    let Value::Expr(e) = v else {
        return None;
    };
    let Expr::PlayerCounters(k, whose) = &**e else {
        return None;
    };
    let whose = match whose {
        PlayerSet::One(PlayerRef::You) => 0,
        PlayerSet::Opponents(PlayerRef::You) => gx_prog::count::COUNT_OPPONENTS,
        _ => return None,
    };
    let id = crate::routine::counter::seat_of(*k).ok()?;
    Some(COUNT_CMDR_MV | COUNT_CMDR_CASTS | whose | u64::from(id))
}

/// The `arg` of "the controller's own this-turn tally" (CR 500.4, 604.3, 613.4c:
/// "for each card you've drawn this turn"): `COUNT_TURN_TALLY` under the
/// commander-casts word, with the tally's id in the low byte. Only a tally the
/// turn always keeps counts: a gated one is written only for a program whose
/// `tally_reads` names it, and a static pump names none. Any other player,
/// every-seat sum or mask of seats is `None`.
fn turn_tally(v: &Value) -> Option<u64> {
    let Value::Expr(e) = v else {
        return None;
    };
    let Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h) = &**e else {
        return None;
    };
    let id = crate::routine::m1p::history::id(*h).ok()?;
    let gated = gx_prog::spell::tally::GATED | gx_prog::spell::tally::MASKS;
    (gated & (1u64 << id) == 0)
        .then_some(COUNT_CMDR_MV | COUNT_CMDR_CASTS | COUNT_TURN_TALLY | u64::from(id))
}

/// The `arg` of the greatest mana value among the effect controller's
/// commanders in whatever zone they are (CR 202.3, 903.3, 903.3e),
/// when `v` is `Expr::Most(ManaValue, Union[all seven zones])` (or the older
/// two-arm command-and-battlefield union) and each arm is "a commander you
/// own". Any other set, property or aggregation is `None`.
///
/// The union is how the parser release reads "the greatest mana value among
/// your commanders", a text that names no zone; the count therefore reads the
/// commander wherever it is (CR 903.3e). No static pump in the release names
/// zones in its text (CR 903.3d would then hold it to them); when the release
/// tells the two texts apart, this takes the unzoned set and the zoned one
/// gets its own bit.
fn commander_mv(v: &Value) -> Option<u64> {
    let Value::Expr(e) = v else {
        return None;
    };
    let Expr::Most(Prop::ManaValue, ObjSet::Union(arms)) = &**e else {
        return None;
    };
    let zones = arms
        .iter()
        .map(commander_zone)
        .collect::<Option<Vec<Zone>>>()?;
    let mut all = zones;
    all.sort_unstable();
    let mut every = [
        Zone::Library,
        Zone::Hand,
        Zone::Battlefield,
        Zone::Graveyard,
        Zone::Stack,
        Zone::Exile,
        Zone::Command,
    ];
    every.sort_unstable();
    let two = [Zone::Battlefield, Zone::Command];
    (all == every || all == two).then_some(COUNT_CMDR_MV)
}

/// The zone a commander set names: a zone set over every player's objects,
/// whose filter is "a commander you own" and the zone's card or permanent
/// kind (CR 903.3).
fn commander_zone(s: &ObjSet) -> Option<Zone> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return None;
    };
    if players.is_some() {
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

/// One count of one zone.
fn single(set: &ObjSet, st: &Subtypes) -> Option<(u64, u16)> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = set
    else {
        return None;
    };
    if *zone == Zone::Hand {
        // CR 402.1: the cards in the ability controller's hand, in the attached
        // host's controller's hand (CR 301.5f, 303.4m), or in all living players'
        // hands combined (CR 604.3, 800.4a).
        let whose = match players {
            Some(PlayerSet::One(PlayerRef::You)) => 0,
            Some(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource))) => {
                COUNT_HAND_HOST
            }
            Some(PlayerSet::All) => COUNT_HAND_ALL,
            _ => return None,
        };
        return (matches!(filter, Filter::Any | Filter::Card)).then_some((COUNT_HAND | whose, 0));
    }
    let c = zone_of(set, st)?;
    if c.face_down {
        return (c.zone == Some(Zone::Battlefield) && c.keyword == 0).then(|| {
            (
                pack(c) | COUNT_FACE_DOWN << COUNT_DISTINCT_SHIFT,
                ext_of(c) | EXT_DISTINCT_TYPES,
            )
        });
    }
    Some((pack(c), ext_of(c)))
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
    // The host test reads a permanent's attachment, which no card has.
    if c.host_creature && *zone != Zone::Battlefield {
        return None;
    }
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
fn sum(a: ZoneCount, b: ZoneCount) -> Option<(u64, u16)> {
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
        && field.supers == yard.supers
        && field.colours == yard.colours
        && field.token == yard.token
        && field.attached == yard.attached
        && field.untapped == yard.untapped
        && !field.face_down
        && !yard.face_down
        && field.host_creature == yard.host_creature
        && field.other == yard.other;
    same.then(|| (pack(field) | COUNT_PLUS_YARD, ext_of(field)))
}

/// The relation bits of a graveyard set's players clause (CR 102.3, 404.1).
fn owner_rel(players: &Option<PlayerSet>) -> Option<u64> {
    match players {
        None | Some(PlayerSet::All) => Some(0),
        Some(PlayerSet::One(PlayerRef::You)) => Some(REL_YOU),
        Some(PlayerSet::Opponents(PlayerRef::You)) => Some(REL_OPPONENT),
        Some(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource))) => Some(REL_HOST),
        _ => None,
    }
}

/// The `ext` word of one zone count: the supertypes, and the tests under
/// `EXT_FLAGS` when it makes one.
fn ext_of(c: ZoneCount) -> u16 {
    let flags = (u16::from(c.colours) << EXT_COLOURS_SHIFT)
        | if c.token { EXT_TOKEN } else { 0 }
        | if c.attached { EXT_ATTACHED_SOURCE } else { 0 };
    u16::from(c.supers) | if flags != 0 { flags | EXT_FLAGS } else { 0 }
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
        | if c.host_creature {
            COUNT_HOST_CREATURE
        } else {
            0
        }
        | yard
}

/// The players a count names by whose permanents it counts (CR 109.4).
fn relation(r: &Relation) -> Result<u64, Refusal> {
    Ok(match r {
        Relation::You => REL_YOU,
        Relation::Opponent => REL_OPPONENT,
        Relation::TargetPlayer(_) => return Err("engine:target player count".into()),
        Relation::NamedOpponent => {
            return Err(crate::filter::NAMED_OPPONENT_SITE.into());
        }
        Relation::EventSubject => return Err(crate::filter::EVENT_PLAYER_SITE.into()),
        Relation::OpponentSeat(_) => return Err("engine:opponent seat count".into()),
        Relation::Bound(_) => return Err("engine:bound player count".into()),
        Relation::ChosenPlayer => return Err("engine:chosen player count".into()),
        Relation::EnchantedPlayer => return Err("engine:enchanted player count".into()),
        Relation::ControllerOf(_) => return Err("engine:object controller count".into()),
        Relation::DefendingPlayerOfSource | Relation::DefendingPlayerOf(_) => {
            return Err("engine:defending player count".into());
        }
    })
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
        Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Token
        | Filter::AttachedTo(_)
        | Filter::FaceDown => walk_ext(f, c),
        // CR 301.5, 303.4: "each Aura attached to a creature": the host's own
        // card type, read from its walked characteristics. Any other host
        // test (its controller, a status, another type) is not one bit.
        Filter::AttachedToMatching(h) if only_creature(h) => {
            c.host_creature = true;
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
            let code = relation(r)?;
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

/// The tests a count's `ext` word carries: a colour, "token", and "attached to
/// the effect's source" (`EXT_COLOURS`, `EXT_TOKEN`, `EXT_ATTACHED_SOURCE`).
fn walk_ext(f: &Filter, c: &mut ZoneCount) -> Result<(), Refusal> {
    match f {
        // CR 205.4: "basic", "snow": the signature's supertype bits (`ext`).
        Filter::Supertype(s) => c.supers |= 1u8 << (*s as u8),
        // CR 105.2: one colour; two at once ("white and blue") are an "and"
        // the mask (any of) cannot carry.
        Filter::Colour(k) => {
            let bit = 1u8 << (*k as u8);
            if c.colours != 0 && c.colours != bit {
                return Err(ATOM.into());
            }
            c.colours = bit;
        }
        // CR 111.1: "each token".
        Filter::Token => c.token = true,
        // CR 301.5, 303.4: "each Aura attached to it"; what is attached to
        // another object is not read.
        Filter::AttachedTo(ObjRef::Source) => c.attached = true,
        // CR 708.2: face-down permanents (`COUNT_FACE_DOWN` under `EXT_DISTINCT_TYPES`).
        Filter::FaceDown => c.face_down = true,
        _ => return Err(ATOM.into()),
    }
    Ok(())
}

/// Whether `f` says "creature" and nothing more (`Permanent` and `Any` say
/// nothing).
fn only_creature(f: &Filter) -> bool {
    match f {
        Filter::Type(t) => *t == gx_ir::filter::CardType::Creature,
        Filter::AllOf(v) => {
            let mut named = v
                .iter()
                .filter(|x| !matches!(x, Filter::Any | Filter::Permanent));
            named.next().is_some_and(only_creature) && named.next().is_none()
        }
        _ => false,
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
