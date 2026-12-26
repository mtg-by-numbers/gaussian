//! `gx-compile::effects::block`: what a continuous effect makes of a [`Rule`]
//! (CR 611.2a, 509.1a-b, 510.1a): an [`Op::Rule`] part, a marked rules part
//! carrying a [`crate::combat`] check on one locked object, or a refusal.

use super::{EffectPart, Rows, SLOT, Table};
use crate::filter::{Refusal, Subtypes};
use crate::statics::Op;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::ObjSet;
use gx_ir::rule::Rule;

/// The part of effect `x` for its rule `r` (CR 611.2c).
pub(super) fn rule_part(x: &Continuous, r: &Rule, st: &Subtypes) -> Result<EffectPart, Refusal> {
    if let Some(op) = crate::rule::effect_op(r) {
        return Ok(EffectPart::new(op, false));
    }
    let one = matches!(
        x.on,
        Recipient::Target(_) | Recipient::Objects(ObjSet::One(_))
    );
    let check = match r {
        Rule::BlockedBy(_) if !one => return Err("engine:blocked by effect set".to_owned()),
        Rule::BlockExtra(_) if !one => return Err("engine:block extra effect set".to_owned()),
        Rule::NoCombatDamage if !one => return Err("engine:no combat damage set".to_owned()),
        Rule::BlockedBy(by) => crate::combat::blocked_by_effect(by, st)?,
        Rule::BlockExtra(n) => crate::combat::block_extra_effect(*n),
        Rule::NoCombatDamage => crate::combat::no_combat_damage(),
        Rule::MaxBlockers(_) => return Err("engine:max blockers not built".to_owned()),
        Rule::MinBlockers(_) => return Err("engine:min blockers not built".to_owned()),
        Rule::CantBlockMatching(_) => return Err("engine:cant block by effect".to_owned()),
        _ => return Err(crate::rule::refusal(r, "effect")),
    };
    let mut p = EffectPart::new(Op::Rule(0), false);
    p.block = Some(Box::new(check));
    Ok(p)
}

impl Rows {
    /// Whether some part of any of the card's routines is a blocker effect's
    /// (`Program::has_combat_checks`).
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
