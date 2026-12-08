//! `gx-compile::effects::grant`: the parts of an effect that grants a keyword
//! or an ability (CR 113.10, 611.2a, 613.1f).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{EffectPart, SLOT};
use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::Granted;
use crate::layout::granted_bits;
use crate::statics::Op;
use gx_ir::keyword::Keyword;

/// The first part of a granted ability (CR 113.10, 611.2a): it compiles onto
/// the card's granted list and the part names it (rebased by
/// `granted::finish`). A granted mana ability with a choice of types is one
/// row per type (CR 605.1a): the parts past the first go to `more`.
pub(super) fn grant_part(
    a: &gx_ir::ability::Ability,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
    more: &mut Vec<EffectPart>,
) -> Result<EffectPart, Refusal> {
    let mut ops = crate::layout::granted::grant_all(a, st, granted)?.into_iter();
    let op = ops.next().ok_or("engine:granted ability kind")?;
    more.extend(ops.map(|op| EffectPart {
        op,
        from_regs: false,
        live: None,
    }));
    Ok(EffectPart {
        op,
        from_regs: false,
        live: None,
    })
}

/// `out` and then `more`, within one effect's [`SLOT`] parts.
pub(super) fn with_more(
    mut out: Vec<EffectPart>,
    mut more: Vec<EffectPart>,
) -> Result<Vec<EffectPart>, Refusal> {
    out.append(&mut more);
    if out.len() >= SLOT {
        return Err("engine:effect parts".into());
    }
    Ok(out)
}

/// The layer-6 part of an effect's keyword grant (CR 613.1f): a keyword
/// with no signature bit, or one the part cannot carry, refuses by name.
pub(super) fn granted_keyword(k: Keyword, st: &Subtypes) -> Result<EffectPart, Refusal> {
    match k {
        Keyword::Devoid => return Err("engine:granted devoid".to_owned()),
        Keyword::Toxic(_) => return Err("engine:granted toxic".to_owned()),
        // CR 702.16a, 613.1f: a quality's filter id rides in the part.
        Keyword::ProtectionFrom(ref q) => {
            return Ok(EffectPart::new(
                Op::AddKeywords(crate::granted_protection::bits(q, st)?),
                false,
            ));
        }
        _ => {}
    }
    let m = granted_bits(k);
    if m == 0 {
        return Err("engine:keyword bit".to_owned());
    }
    Ok(EffectPart::new(Op::AddKeywords(m), false))
}
