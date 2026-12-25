//! `gx-compile::effects::block`: the part of a "can't be blocked by" effect
//! (CR 509.1b, 611.2a) or of "can block an additional creature this turn" (CR
//! 509.1a), or of "assigns no combat damage this turn" (CR 510.1a): a marked
//! rules part of one locked object, its combat check riding
//! beside it (`crate::combat::blocked_by_effect`, `block_extra_effect`,
//! `Program::effect_block`).

use super::{EffectPart, Rows, SLOT, Table};
use crate::filter::{Refusal, Subtypes};
use crate::statics::Op;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::ObjSet;
use gx_prog::combat::{Check, Kind};

/// The part of effect `x` for its change `c`: only a target or one
/// named object (fixed as the effect begins, CR 611.2c) has a record that
/// names it. "Can't block [an attacker]" has no record that names its
/// attacker, and the blocker counts have no reader.
pub(super) fn part(x: &Continuous, c: &Change, st: &Subtypes) -> Result<EffectPart, Refusal> {
    let one = matches!(
        x.on,
        Recipient::Target(_) | Recipient::Objects(ObjSet::One(_))
    );
    let check = match c {
        Change::BlockedBy(_) if !one => return Err("engine:blocked by effect set".to_owned()),
        Change::BlockExtra(_) if !one => return Err("engine:block extra effect set".to_owned()),
        Change::BlockedBy(by) => crate::combat::blocked_by_effect(by, st)?,
        Change::BlockExtra(n) => crate::combat::block_extra_effect(*n),
        Change::NoCombatDamage if !one => return Err("engine:no combat damage set".to_owned()),
        Change::NoCombatDamage => Check {
            kind: Kind::NoCombatDamage,
            ..Check::default()
        },
        Change::MaxBlockers(_) => return Err("engine:max blockers not built".to_owned()),
        Change::MinBlockers(_) => return Err("engine:min blockers not built".to_owned()),
        _ => return Err("engine:cant block by effect".to_owned()),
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
