//! `gx-scenario::vizier::types`: the creature subtype list an
//! "every creature type" object shows (CR 205.3m, 702.73a): the engine's own.

/// Every creature subtype, sorted.
pub fn creature_types() -> Vec<String> {
    let mut out: Vec<String> = gx_prog::subtype_kinds::names("creature")
        .map(String::from)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// 02-signature's card type bit of a dungeon (CR 309.1).
pub(super) const DUNGEON: u16 = 1 << 4;
