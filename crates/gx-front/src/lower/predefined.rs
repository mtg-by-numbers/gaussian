//! `gx-front::lower::predefined`: a predefined token (CR 111.10) the release
//! names but gives no subtype, completed from the rule that defines it.
//!
//! The release names some rule-defined artifact tokens explicitly and leaves
//! `subtypes` empty, though each such token has the artifact type of its own
//! name (CR 111.10x, 205.3g). Lowering takes what it is given, so the subtype
//! is added here, only for a recipe whose words say the rules define it.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use gx_ir::filter::CardType;
use gx_ir::tokens::TokenFace;

pub use gx_ir::tokens::NAMED_ARTIFACT_TOKENS;

/// The face of the token list item `t` whose recipe is `Defined` `d`, completed
/// from its `words`: what a lane that makes the token itself lowers.
pub fn face(t: &Value, d: &Value) -> Result<TokenFace, super::Refusal> {
    let mut face = super::tokens::face(d)?;
    complete(&mut face, t)?;
    Ok(face)
}

/// Complete `face` when the `words` of the token list item `t` are the `Rules`' (CR 111.10) and it is
/// one of [`NAMED_ARTIFACT_TOKENS`] with no subtype. Words that are neither those nor the creating
/// effect's are refused.
pub fn complete(face: &mut TokenFace, t: &Value) -> Result<(), super::Refusal> {
    let rules = match t.get("words").map(Value::str) {
        Some(Some("Rules")) => true,
        None | Some(Some("CreatingEffect")) => false,
        _ => return Err(super::shape("token words")),
    };
    let Some(name) = face.name.as_deref() else {
        return Ok(());
    };
    if rules
        && face.types == [CardType::Artifact]
        && face.subtypes.is_empty()
        && let Some(n) = NAMED_ARTIFACT_TOKENS.iter().find(|n| **n == name)
    {
        face.subtypes.push((*n).to_owned());
    }
    Ok(())
}
