//! `gx-front::lower::family_filter`: the filter of "that has <keyword family>"
//! (`ObjectFilter::HasKeywordFamily`; #4398). A family with a signature bit is
//! that bit (decayed, CR 702.147; toxic, CR 702.164: the bit is layered, so a
//! granted toxic counts and the number is not asked). A family with no bit is
//! one fact of the face the object has ([`Filter::HasFamily`]): convoke
//! (CR 702.51a), flashback (CR 702.34a), unearth (CR 702.84a), morph (CR
//! 702.37a), suspend (CR 702.62a), kicker (CR 702.33a), warp (CR 702.185a) and disturb (CR 702.146a). Hexproof refuses: its family includes
//! "hexproof from" (CR 702.11d), which has a bit of its own; every other
//! family refuses by name, `KeywordFamily::<name>`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::Refusal;
use crate::json::Value;
use gx_ir::filter::{Filter, KeywordFamily};
use gx_ir::keyword::Keyword;

/// The filter of the family `name`.
pub(super) fn filter(name: &str) -> Result<Filter, Refusal> {
    let fact = |f| Ok(Filter::HasFamily(f));
    match name {
        "Decayed" => Ok(Filter::Keyword(Keyword::Decayed)),
        "Toxic" => Ok(Filter::Keyword(Keyword::Toxic(0))),
        "Convoke" => fact(KeywordFamily::Convoke),
        "Flashback" => fact(KeywordFamily::Flashback),
        "Unearth" => fact(KeywordFamily::Unearth),
        "Morph" => fact(KeywordFamily::Morph),
        "Suspend" => fact(KeywordFamily::Suspend),
        "Kicker" => fact(KeywordFamily::Kicker),
        "Warp" => fact(KeywordFamily::Warp),
        "Disturb" => fact(KeywordFamily::Disturb),
        _ => Err(format!("KeywordFamily::{name}")),
    }
}

/// The filter of "with an activated ability", of the kind `a` names (`HasActivatedAbility`): "with a
/// mana ability" is of a triggered one too (CR 605.1b), and cycling is one (CR 702.29a).
pub(super) fn ability(a: &Value) -> Result<Filter, Refusal> {
    let family = match a.str() {
        Some("Any") => KeywordFamily::Activated,
        Some("Mana") => KeywordFamily::ManaAbility,
        Some("Cycling") => KeywordFamily::Cycling,
        None if a.get("Not").and_then(Value::str) == Some("Mana") => {
            KeywordFamily::ActivatedNotMana
        }
        _ => return Err("ObjectFilter::HasActivatedAbility".into()),
    };
    Ok(Filter::HasFamily(family))
}
