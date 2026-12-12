//! `gx-compile::effects::block`: the part of a "can't be blocked by" effect
//! (CR 509.1b, 611.2a): a marked rules part of one locked object, its blocker
//! filter riding beside it as a combat check (`crate::combat::blocked_by_effect`,
//! `Program::effect_block`).

use super::{EffectPart, Rows, SLOT, Table};
use crate::filter::{Refusal, Subtypes};
use crate::statics::Op;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::Filter;

/// The part of effect `x` that bars the blockers `by`: only a target (one
/// object, fixed as the effect begins, CR 611.2c) has a record that names it.
pub(super) fn part(x: &Continuous, by: &Filter, st: &Subtypes) -> Result<EffectPart, Refusal> {
    if !matches!(x.on, Recipient::Target(_)) {
        return Err("engine:blocked by effect set".to_owned());
    }
    let mut p = EffectPart::new(Op::Rule(0), false);
    p.block = Some(Box::new(crate::combat::blocked_by_effect(by, st)?));
    Ok(p)
}

impl Rows {
    /// Whether some part of any of the card's routines is a "can't be blocked
    /// by" effect's (`Program::has_combat_checks`).
    pub fn any_block(&self) -> bool {
        std::iter::once(&self.spell)
            .chain(&self.abilities)
            .chain(&self.triggers)
            .any(|t| t.iter().flatten().any(|p| p.block.is_some()))
    }

    /// Part `part` of the table `t`, by reference.
    pub fn part_ref(t: &Table, part: u8) -> Option<&EffectPart> {
        let p = usize::from(part);
        t.get(p / SLOT)?.get(p % SLOT)
    }
}
