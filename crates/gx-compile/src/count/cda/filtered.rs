//! `gx-compile::count::cda::filtered`: extended CDA object counts that share
//! `EXT_DISTINCT_TYPES` + `COUNT_DISTINCT_SHIFT` modes (`COUNT_EXILE..=COUNT_SUBTYPES_SUM`):
//! exile, exile+graveyard, conjunction of card types, negated supertype, negated
//! subtype, named permanents, chosen colour, subtype disjunction (2–3 subtypes),
//! and subtype-count sum (CR 105.3, 107.1a, 201.2, 205.2a, 205.3m, 205.4, 406.1,
//! 604.3, 607.2d).

use super::super::{
    COUNT_DISTINCT_SHIFT, COUNT_YARD, EXT_DISTINCT_TYPES, REL_OPPONENT, REL_YOU, ZoneCount, ext_of,
    pack, walk, zone_of,
};
use crate::filter::{Subtypes, type_bit};
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::count::{
    COUNT_ALL_TYPES, COUNT_CHOSEN_COLOUR, COUNT_EXILE, COUNT_EXILE_PLUS_YARD, COUNT_NAMED,
    COUNT_NOT_SUBTYPE, COUNT_NOT_SUPERTYPES, COUNT_SUBTYPES_ANY, COUNT_SUBTYPES_SUM,
};

/// Special battlefield predicate carried in `EXT_DISTINCT_TYPES` + `COUNT_DISTINCT_SHIFT`.
enum Special {
    AllTypes,
    NotSupertypes(u8),
    NotSubtype(u16),
    Named(u16),
    ChosenColour,
    SubtypesAny(Vec<u16>),
}

/// Packs extended CDA counts (exile, exile+yard, subtype sums, and special
/// battlefield filters) that plain `count::packed` does not carry.
pub(super) fn pack_cda(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    match v {
        Value::Count(set) => exile_single(set, st).or_else(|| battlefield_special(set, st)),
        Value::Expr(e) => match &**e {
            Expr::Add(Value::Count(a), Value::Count(b)) => {
                exile_plus_yard(a, b, st).or_else(|| subtypes_sum(a, b, st))
            }
            _ => None,
        },
        _ => None,
    }
}

/// Walks an exile set's filter, mapping `Filter::Owner` into `rel` (CR 406.1, 108.3).
fn walk_exile(f: &Filter, c: &mut ZoneCount, st: &Subtypes) -> Option<()> {
    match f {
        Filter::AllOf(v) => v.iter().try_for_each(|x| walk_exile(x, c, st)),
        Filter::Owner(r) => {
            let code = match r {
                Relation::You => REL_YOU,
                Relation::Opponent => REL_OPPONENT,
                _ => return None,
            };
            if c.rel != 0 && c.rel != code {
                return None;
            }
            c.rel = code;
            Some(())
        }
        other => walk(other, c, st).ok(),
    }
}

fn exile_of(set: &ObjSet, st: &Subtypes) -> Option<ZoneCount> {
    let ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter,
    } = set
    else {
        return None;
    };
    let mut c = ZoneCount::default();
    walk_exile(filter, &mut c, st)?;
    if c.host_creature || c.keyword != 0 {
        return None;
    }
    Some(ZoneCount {
        zone: Some(Zone::Exile),
        ..c
    })
}

fn same_qualities(a: ZoneCount, b: ZoneCount) -> bool {
    a.types == b.types
        && a.subtype == b.subtype
        && a.rel == b.rel
        && a.not_types == b.not_types
        && a.keyword == b.keyword
        && a.supers == b.supers
        && a.colours == b.colours
        && a.token == b.token
        && a.attached == b.attached
        && a.untapped == b.untapped
        && a.host_creature == b.host_creature
        && a.other == b.other
}

/// CR 406.1, 604.3: cards in exile (e.g. "cards you own in exile").
fn exile_single(set: &ObjSet, st: &Subtypes) -> Option<(u64, u16)> {
    let c = exile_of(set, st)?;
    Some((
        pack(c) | COUNT_EXILE << COUNT_DISTINCT_SHIFT,
        ext_of(c) | EXT_DISTINCT_TYPES,
    ))
}

/// CR 404.1, 406.1, 604.3: matching cards in exile plus graveyards (e.g.
/// "instant and sorcery cards you own in exile and in your graveyard").
fn exile_plus_yard(a: &ObjSet, b: &ObjSet, st: &Subtypes) -> Option<(u64, u16)> {
    let (ex, gy) = match (exile_of(a, st), zone_of(b, st)) {
        (Some(ex), Some(gy)) if gy.zone == Some(Zone::Graveyard) => (ex, gy),
        _ => match (zone_of(a, st), exile_of(b, st)) {
            (Some(gy), Some(ex)) if gy.zone == Some(Zone::Graveyard) => (ex, gy),
            _ => return None,
        },
    };
    same_qualities(ex, gy).then(|| {
        (
            pack(ex) | COUNT_YARD | COUNT_EXILE_PLUS_YARD << COUNT_DISTINCT_SHIFT,
            ext_of(ex) | EXT_DISTINCT_TYPES,
        )
    })
}

/// CR 107.1a, 205.3m, 604.3: sum of two battlefield subtype counts (e.g.
/// "Forests you control plus Treefolk you control"); a permanent with both
/// subtypes counts twice.
fn subtypes_sum(a: &ObjSet, b: &ObjSet, st: &Subtypes) -> Option<(u64, u16)> {
    let (za, zb) = (zone_of(a, st)?, zone_of(b, st)?);
    if za.zone != Some(Zone::Battlefield)
        || zb.zone != Some(Zone::Battlefield)
        || za.subtype == 0
        || zb.subtype == 0
        || za.types != 0
        || zb.types != 0
        || za.not_types != 0
        || zb.not_types != 0
        || za.keyword != 0
        || zb.keyword != 0
    {
        return None;
    }
    let a0 = ZoneCount { subtype: 0, ..za };
    let b0 = ZoneCount { subtype: 0, ..zb };
    same_qualities(a0, b0).then(|| {
        (
            pack(a0)
                | u64::from(za.subtype)
                | (u64::from(zb.subtype) << 32)
                | COUNT_SUBTYPES_SUM << COUNT_DISTINCT_SHIFT,
            ext_of(a0) | EXT_DISTINCT_TYPES,
        )
    })
}

fn set_special(slot: &mut Option<Special>, s: Special) -> Option<()> {
    if slot.is_some() {
        return None;
    }
    *slot = Some(s);
    Some(())
}

/// Walks a battlefield filter allowing at most one [`Special`] predicate.
fn walk_special(
    f: &Filter,
    c: &mut ZoneCount,
    sp: &mut Option<Special>,
    st: &Subtypes,
) -> Option<()> {
    match f {
        Filter::AllOf(v) => v.iter().try_for_each(|x| walk_special(x, c, sp, st)),
        Filter::Type(t) => {
            let bit = 1u16 << type_bit(*t);
            if c.types == 0 || c.types == bit {
                c.types = bit;
            } else {
                if !matches!(sp, None | Some(Special::AllTypes)) {
                    return None;
                }
                c.types |= bit;
                *sp = Some(Special::AllTypes);
            }
            Some(())
        }
        Filter::AnyOf(v) if !v.is_empty() && v.iter().all(|x| matches!(x, Filter::Subtype(_))) => {
            if v.len() > 3 {
                return None;
            }
            let mut ids = Vec::with_capacity(v.len());
            for x in v {
                let Filter::Subtype(name) = x else {
                    return None;
                };
                ids.push(st.id(name).ok()?);
            }
            set_special(sp, Special::SubtypesAny(ids))
        }
        Filter::Not(b) => match &**b {
            Filter::Supertype(s) => {
                let bit = 1u8 << (*s as u8);
                match sp {
                    Some(Special::NotSupertypes(m)) => {
                        *m |= bit;
                        Some(())
                    }
                    None => {
                        *sp = Some(Special::NotSupertypes(bit));
                        Some(())
                    }
                    _ => None,
                }
            }
            Filter::Subtype(name) => set_special(sp, Special::NotSubtype(st.id(name).ok()?)),
            _ => walk(f, c, st).ok(),
        },
        Filter::Named(name) => set_special(sp, Special::Named(st.resolve_card_name(name)?)),
        Filter::SharesNameWith(ObjRef::Source) => set_special(sp, Special::Named(0)),
        Filter::ChosenColour => set_special(sp, Special::ChosenColour),
        other => walk(other, c, st).ok(),
    }
}

/// Packs special battlefield CDA filters (`AllTypes`, `NotSupertypes`,
/// `NotSubtype`, `Named`, `ChosenColour`, `SubtypesAny`).
fn battlefield_special(set: &ObjSet, st: &Subtypes) -> Option<(u64, u16)> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return None;
    };
    let mut c = ZoneCount {
        zone: Some(Zone::Battlefield),
        ..ZoneCount::default()
    };
    let mut sp = None;
    walk_special(filter, &mut c, &mut sp, st)?;
    if c.keyword != 0 {
        return None;
    }
    let ext = ext_of(c) | EXT_DISTINCT_TYPES;
    match sp? {
        Special::AllTypes => Some((pack(c) | COUNT_ALL_TYPES << COUNT_DISTINCT_SHIFT, ext)),
        Special::NotSupertypes(mask) if c.supers == 0 => Some((
            pack(c) | COUNT_NOT_SUPERTYPES << COUNT_DISTINCT_SHIFT,
            ext | u16::from(mask),
        )),
        Special::NotSubtype(id) if c.subtype == 0 => Some((
            pack(c) | (u64::from(id) << 32) | COUNT_NOT_SUBTYPE << COUNT_DISTINCT_SHIFT,
            ext,
        )),
        Special::Named(id) if c.subtype == 0 => Some((
            pack(c) | (u64::from(id) << 32) | COUNT_NAMED << COUNT_DISTINCT_SHIFT,
            ext,
        )),
        Special::ChosenColour => Some((pack(c) | COUNT_CHOSEN_COLOUR << COUNT_DISTINCT_SHIFT, ext)),
        Special::SubtypesAny(ids) if c.types == 0 && c.not_types == 0 && c.subtype == 0 => {
            let s1 = u64::from(*ids.first().unwrap_or(&0));
            let s2 = u64::from(*ids.get(1).unwrap_or(&0));
            let s3 = u64::from(*ids.get(2).unwrap_or(&0));
            Some((
                pack(c) | s1 | (s2 << 32) | (s3 << 48) | COUNT_SUBTYPES_ANY << COUNT_DISTINCT_SHIFT,
                ext,
            ))
        }
        _ => None,
    }
}
