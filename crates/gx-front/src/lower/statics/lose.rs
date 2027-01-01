//! `lower::statics::lose`: `Change::LosesAbility` lowered to
//! `Change::LoseKeyword` (CR 613.1f).
//!
//! Oracle-grammar represents "loses [ability]" as `Change::LosesAbility` over
//! an `Operand::Term` of family `CheckHasable`. The forms that name a layer-6
//! keyword with a signature bit — or a whole parameterised keyword family
//! (`AnyHexproof`, CR 702.11e; `AnyProtection`, CR 702.16a; `AnyWard`,
//! CR 702.21a; `AnyLandwalk`, CR 702.14a) — with no operands lower to
//! [`Change::LoseKeyword`]. Every other operand or `CheckHasable` form
//! (`ThisAbility`, `NonManaAbility`, `TheChosenAbility`, `Enchant`,
//! parameterised `Landwalk` or `ProtectionFromColor`, `Banding`, or a full
//! `Ability` node) keeps its own kind refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::cost::ManaCost;
use gx_ir::keyword::Keyword;

/// Lowers the operand of a `Change::LosesAbility` node to
/// [`Change::LoseKeyword`], or refuses by its operand / term kind.
pub(in crate::lower) fn change(a: &Value) -> Result<Change, Refusal> {
    any_quality(a).map(Change::LoseKeyword)
}

/// The keyword that the operand `a` names, a whole family of it as its quality of none.
pub(super) fn any_quality(a: &Value) -> Result<Keyword, Refusal> {
    if kind(a) != Some("Term") {
        return Err(format!("Operand::{}", kind(a).unwrap_or("?")));
    }
    let t = args(a);
    let family = t.get("family").and_then(Value::str).unwrap_or("None");
    let form = t.get("form").and_then(Value::str).unwrap_or("None");
    let refuse = || format!("Operand::Term[{family}/{form}]");
    if family != "CheckHasable" {
        return Err(refuse());
    }
    if t.get("operands")
        .and_then(Value::arr)
        .is_some_and(|ops| !ops.is_empty())
    {
        return Err(refuse());
    }
    Ok(match form {
        "AnyHexproof" => Keyword::Hexproof,
        "AnyProtection" => Keyword::Protection(0),
        "AnyWard" => Keyword::Ward(ManaCost::default()),
        "AnyLandwalk" => Keyword::Landwalk(0),
        // `Hexproof` is `AnyHexproof` in `CheckHasable`; `Devoid` is a CDA
        // (CR 702.114a) and `TrampleOverPlaneswalkers` has no signature bit.
        "Hexproof" | "Devoid" | "TrampleOverPlaneswalkers" => return Err(refuse()),
        other => Keyword::of(other).ok_or_else(refuse)?,
    })
}

/// The one change of a static that says "lose [keyword] and can't have or gain [keyword]" (CR
/// 113.11), or `None` for any other list. A ban without the loss is not printed: it refuses as the
/// kind of its rule.
pub(in crate::lower) fn barred(changes: &[Value]) -> Option<Result<Change, Refusal>> {
    let [lost, rule] = changes else { return None };
    if kind(lost) != Some("LosesAbility") || kind(rule) != Some("Rule") {
        return None;
    }
    let ban = args(rule).get("CantGainAbility")?;
    if ban != args(lost) {
        return Some(Err("RuleChange::CantGainAbility".to_owned()));
    }
    // Each of the two is read: what is lost is what is barred.
    let both = change(args(lost)).and_then(|gone| Ok((gone, change(ban)?)));
    Some(both.and_then(|both| match both {
        (Change::LoseKeyword(gone), Change::LoseKeyword(k)) if gone == k => {
            Ok(Change::CantHaveKeyword(k))
        }
        _ => Err("RuleChange::CantGainAbility".to_owned()),
    }))
}
