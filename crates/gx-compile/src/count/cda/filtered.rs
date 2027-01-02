//! `gx-compile::count::cda::filtered`: extended CDA object counts that share
//! `EXT_DISTINCT_TYPES` + `COUNT_DISTINCT_SHIFT` modes: exile, exile+graveyard and the sum of two
//! subtype counts (CR 107.1a, 205.3m, 406.1, 604.3). Any other set of permanents is counted by the
//! filter beside the static (`count::by_filter`).

use super::super::{
    COUNT_DISTINCT_SHIFT, COUNT_YARD, EXT_DISTINCT_TYPES, REL_OPPONENT, REL_YOU, ZoneCount, ext_of,
    pack, walk, zone_of,
};
use crate::filter::Subtypes;
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, KeywordFamily, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::count::{
    COUNT_EXILE, COUNT_EXILE_PLUS_YARD, COUNT_SUBTYPES_SUM, COUNT_YARD_PLUS_EXILE_FLASHBACK,
};

/// Packs extended CDA counts (exile, exile+yard and subtype sums) that plain `count::packed` does
/// not carry.
pub(super) fn pack_cda(v: &Value, st: &Subtypes) -> Option<(u64, u16)> {
    match v {
        Value::Count(set) => exile_single(set, st),
        Value::Expr(e) => match &**e {
            Expr::Add(Value::Count(a), Value::Count(b)) => exile_plus_yard(a, b, st)
                .or_else(|| yard_plus_flashback(a, b, st))
                .or_else(|| yard_plus_flashback(b, a, st))
                .or_else(|| subtypes_sum(a, b, st)),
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

/// CR 107.1a, 404.1, 406.1, 702.34a: matching cards in graveyards plus the cards with flashback in exile that
/// the same players own.
fn yard_plus_flashback(yard: &ObjSet, exile: &ObjSet, st: &Subtypes) -> Option<(u64, u16)> {
    let ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::AllOf(parts),
    } = exile
    else {
        return None;
    };
    let gy = zone_of(yard, st).filter(|c| c.zone == Some(Zone::Graveyard) && c.keyword == 0)?;
    let (mut rest, mut flashbacks) = (ZoneCount::default(), 0);
    let mut left: Vec<&Filter> = parts.iter().collect();
    while let Some(f) = left.pop() {
        match f {
            Filter::AllOf(v) => left.extend(v),
            Filter::HasFamily(KeywordFamily::Flashback) => flashbacks += 1,
            f => walk_exile(f, &mut rest, st)?,
        }
    }
    // Nothing but the owner is asked of the cards in exile, and it is the graveyard's.
    let owner = ZoneCount {
        rel: gy.rel,
        ..ZoneCount::default()
    };
    let plain = pack(rest) == pack(owner) && ext_of(rest) == 0;
    (plain && flashbacks == 1).then(|| {
        (
            pack(gy) | COUNT_YARD_PLUS_EXILE_FLASHBACK << COUNT_DISTINCT_SHIFT,
            ext_of(gy) | EXT_DISTINCT_TYPES,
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
