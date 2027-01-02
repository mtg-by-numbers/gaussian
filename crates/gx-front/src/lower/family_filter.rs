//! `gx-front::lower::family_filter`: the filter of "that has <keyword family>"
//! (`ObjectFilter::HasKeywordFamily`; #4398). A family with a signature bit is
//! that bit (decayed, CR 702.147; toxic, CR 702.164: the bit is layered, so a
//! granted toxic counts and the number is not asked). A family with no bit is
//! one fact of the face the object has ([`Filter::HasFamily`]): convoke
//! (CR 702.51a), flashback (CR 702.34a), unearth (CR 702.84a), morph (CR
//! 702.37a), suspend (CR 702.62a), kicker (CR 702.33a), warp (CR 702.185a), disturb (CR 702.146a),
//! mutate (CR 702.140a), or a word the object prints or was given ([`word`]). Hexproof is that of
//! "hexproof from" too (CR 702.11d); every other family refuses by name, `KeywordFamily::<name>`.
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
        "Disguise" => fact(KeywordFamily::Disguise),
        "Suspend" => fact(KeywordFamily::Suspend),
        "Kicker" => fact(KeywordFamily::Kicker),
        "Warp" => fact(KeywordFamily::Warp),
        "Disturb" => fact(KeywordFamily::Disturb),
        "Mutate" => fact(KeywordFamily::Mutate),
        "DoctorsCompanion" => fact(KeywordFamily::DoctorsCompanion),
        "Partner" => fact(KeywordFamily::Partner),
        "Freerunning" => fact(KeywordFamily::Freerunning),
        "Cascade" => Ok(Filter::Keyword(Keyword::Cascade)),
        "Protection" => Ok(Filter::Keyword(Keyword::Protection(0))),
        // CR 702.11d: "hexproof from [quality]" is a hexproof ability.
        "Hexproof" => fact(KeywordFamily::AnyHexproof),
        _ => word(name).map_or_else(|| Err(format!("KeywordFamily::{name}")), fact),
    }
}

/// The family of the keyword `name` that the IR carries as other abilities, beside which
/// [`Keyword::Word`] says that they are that keyword.
pub(super) fn word(name: &str) -> Option<KeywordFamily> {
    Some(match name {
        "Awaken" => KeywordFamily::Awaken,
        "Fading" => KeywordFamily::Fading,
        "LevelUp" => KeywordFamily::LevelUp,
        "Modular" => KeywordFamily::Modular,
        "Rampage" => KeywordFamily::Rampage,
        _ => return None,
    })
}

/// The filter of "with islandwalk", the one landwalk `a` that is asked for by name (CR 702.14a).
pub(super) fn landwalk(a: &Value) -> Result<Filter, Refusal> {
    match super::mech::landwalk(super::args(a)) {
        Ok(Keyword::Landwalk(super::mech::ISLANDWALK)) => {
            Ok(Filter::HasFamily(KeywordFamily::Islandwalk))
        }
        _ => Err("Keyword::Landwalk".into()),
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
