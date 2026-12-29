//! `gx-compile::count::cda`: packing for characteristic-defining counted sizes
//! (CR 208.2a, 604.3, 613.4a): distinct values (land types, colours, names),
//! mana symbols (devotion, graveyard chroma), greatest mana value, and small
//! positive constant multipliers.

mod filtered;

use super::{
    COUNT_DISTINCT_SHIFT, EXT_DISTINCT_TYPES, EXT_FLAGS, REL_YOU, SCALE_EXT, SCALE_MAX, by_filter,
    counters_on_source, distinct_on_field, ext_of, pack, pack_scale, packed, seat_counters, sum,
    turn_tally, zone_of,
};
use crate::filter::Subtypes;
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::filter::{ObjSet, Prop, Zone};
use gx_ir::value::Value;
use gx_prog::count::{AGG_MANA_SYMBOLS_BIT, AGG_MAX_MV, AGG_MAX_POWER, DISTINCT_NAMES};

/// The `(arg, ext)` of a characteristic-defining counted size (CR 604.3a,
/// 613.4a) applied to both sides (`*/*`).
pub fn size_arg(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    size_arg_scaled(v, st, (true, true))
}

/// [`size_arg`] with the sides `(power, toughness)` that the CDA sets, so a
/// small positive multiplier (`2 * count`, CR 107.1a) packs its signed scale
/// into `ext` when `EXT_FLAGS` is clear.
pub fn size_arg_scaled(v: &Value, st: &Subtypes, sides: (bool, bool)) -> Option<(u64, u16)> {
    let (scale_k, inner) = match v {
        Value::Expr(e) => match &**e {
            Expr::Mul(Value::Fixed(k), x) | Expr::Mul(x, Value::Fixed(k))
                if (1..=SCALE_MAX).contains(k) =>
            {
                (*k as i8, x)
            }
            _ => (1, v),
        },
        _ => (1, v),
    };
    let (arg, ext) = size_base(inner, st)?;
    if scale_k == 1 {
        return Some((arg, ext));
    }
    let sp = if sides.0 { scale_k } else { 0 };
    let st_k = if sides.1 { scale_k } else { 0 };
    let scale = pack_scale(sp, st_k);
    if ext & EXT_FLAGS != 0 && scale & SCALE_EXT != 0 {
        return None;
    }
    Some((arg, ext | scale))
}

/// Unscaled CDA size count: an amount of players or linked cards ([`super::amount`]),
/// plain/sum/distinct-yard counts, this-turn tallies, the source's counters, the controller's,
/// distinct land types/colours/names on battlefield, mana symbols (devotion or
/// graveyard chroma), and greatest mana value (battlefield, graveyard, or both); in the end any set of
/// permanents, by the filter that then rides beside the static ([`super::size_filter`]).
pub(super) fn size_base(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    super::amount::word(v, st)
        .map(|a| (a, 0))
        .or_else(|| packed(v, st))
        .or_else(|| turn_tally(v).map(|a| (a, 0)))
        .or_else(|| seat_counters(v).map(|a| (a, 0)))
        .or_else(|| counters_on_source(v, st))
        .or_else(|| distinct_on_field(v, st))
        .or_else(|| distinct_names(v, st))
        .or_else(|| mana_symbols(v, st))
        .or_else(|| greatest(v, st))
        .or_else(|| filtered::pack_cda(v, st))
        .or_else(|| super::chosen::word(v, st))
        .or_else(|| by_filter(v, st).map(|(_, word)| (word, 0)))
}

/// CR 201.2, 604.3: different names among battlefield permanents (e.g. lands
/// with different names you control).
fn distinct_names(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    let Value::Expr(e) = v else {
        return None;
    };
    let Expr::Distinct(s, DistinctProp::Names) = &**e else {
        return None;
    };
    let c = zone_of(s, st)?;
    (c.zone == Some(Zone::Battlefield) && c.keyword == 0).then(|| {
        (
            pack(c) | DISTINCT_NAMES << COUNT_DISTINCT_SHIFT,
            ext_of(c) | EXT_DISTINCT_TYPES,
        )
    })
}

/// CR 700.5, 604.3: mana symbols of the colours in `mask` (WUBRG bits 0..5)
/// across permanents you control (`Devotion`) or a graveyard set (`ManaSymbols`).
fn mana_symbols(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    let Value::Expr(e) = v else {
        return None;
    };
    match &**e {
        Expr::Devotion(mask) if *mask != 0 && *mask <= 0x1F => Some((
            REL_YOU | (AGG_MANA_SYMBOLS_BIT | u64::from(*mask)) << COUNT_DISTINCT_SHIFT,
            EXT_DISTINCT_TYPES,
        )),
        Expr::ManaSymbols(mask, set) if *mask != 0 && *mask <= 0x1F => {
            let c = zone_of(set, st)?;
            (c.keyword == 0).then(|| {
                (
                    pack(c) | (AGG_MANA_SYMBOLS_BIT | u64::from(*mask)) << COUNT_DISTINCT_SHIFT,
                    ext_of(c) | EXT_DISTINCT_TYPES,
                )
            })
        }
        _ => None,
    }
}

/// CR 202.3, 208.1, 604.3: greatest mana value or power among battlefield permanents, graveyard
/// cards, or the union of one matching battlefield set and graveyard set.
fn greatest(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    let Value::Expr(e) = v else {
        return None;
    };
    let (of, set) = match &**e {
        Expr::Most(Prop::ManaValue, set) => (AGG_MAX_MV, set),
        // Wrong compile (scenario mutant): the greatest mana value.
        Expr::Most(Prop::Power, set)
            if crate::toggle::on("static-greatest-power-is-mana-value") =>
        {
            (AGG_MAX_MV, set)
        }
        Expr::Most(Prop::Power, set) => (AGG_MAX_POWER, set),
        _ => return None,
    };
    let (arg, ext) = match set {
        ObjSet::Union(arms) => {
            let [a, b] = arms.as_slice() else {
                return None;
            };
            let (za, zb) = (zone_of(a, st)?, zone_of(b, st)?);
            if za.keyword != 0 || zb.keyword != 0 {
                return None;
            }
            sum(za, zb)?
        }
        s => {
            let c = zone_of(s, st)?;
            if c.keyword != 0 {
                return None;
            }
            (pack(c), ext_of(c))
        }
    };
    Some((arg | of << COUNT_DISTINCT_SHIFT, ext | EXT_DISTINCT_TYPES))
}
