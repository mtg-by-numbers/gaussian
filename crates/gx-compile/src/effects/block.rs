//! `gx-compile::effects::block`: what a continuous effect makes of a [`Rule`]
//! (CR 611.2a, 508.1d, 509.1a-c, 510.1a): an [`Op::Rule`] part, a marked rules
//! part carrying a [`crate::combat`] check, or a refusal.

use super::{EffectPart, Rows, SLOT, Table};
use crate::filter::{Refusal, Subtypes};
use crate::routine::{Compiled, Text};
use crate::rule::{ATTACK_PLAYER, ATTACK_PLAYER_REG};
use crate::statics::Op;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::rule::Rule;
use gx_prog::combat::Scope as CheckScope;

/// Whether `r` loads its runtime seat or attacker `ObjRef` into
/// [`ATTACK_PLAYER_REG`] before `ADD_EFFECT` (CR 508.1d, 509.1c).
const fn uses_reg(r: &Rule) -> bool {
    matches!(
        r,
        Rule::MustAttackPlayer(_) | Rule::MustBlockObject(ObjRef::Target(_) | ObjRef::EventSubject)
    )
}

/// Number of combat-requirement rules in `x` that load [`ATTACK_PLAYER_REG`].
pub(super) fn reg_count(x: &Continuous) -> usize {
    x.changes
        .iter()
        .filter(|c| matches!(c, Change::Rule(r) if uses_reg(r)))
        .count()
}

/// Whether `x` loads [`ATTACK_PLAYER_REG`] before its `ADD_EFFECT`.
pub(super) fn needs_reg(x: &Continuous) -> bool {
    reg_count(x) > 0
}

/// Loads [`ATTACK_PLAYER_REG`] when `x` carries a player-directed attack or
/// target-attacker block requirement. Returns `Ok(true)` when the attacker is
/// `ObjRef::EventSubject` and [`emit_event_subject_add`] must wrap `ADD_EFFECT`.
pub(super) fn emit_reg(
    x: &Continuous,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<bool, Refusal> {
    let reg = ATTACK_PLAYER_REG as u8;
    for ch in &x.changes {
        let Change::Rule(r) = ch else { continue };
        match &**r {
            Rule::MustAttackPlayer(p) => {
                if t.held(c) > reg || t.next > reg {
                    return Err("engine:effect X registers".into());
                }
                let op = match *p {
                    PlayerRef::You => "ctx.controller".to_owned(),
                    PlayerRef::Target(j) => {
                        c.targets = c.targets.max(j + 1);
                        format!("r{}", t.copy(j))
                    }
                    _ => return Err("engine:attack player".into()),
                };
                t.lines.push(format!("LOAD r{reg}, {op}"));
                c.regs = c.regs.max(reg + 1);
            }
            Rule::MustBlockObject(ObjRef::Target(j)) => {
                if t.held(c) > reg || t.next > reg {
                    return Err("engine:effect X registers".into());
                }
                c.targets = c.targets.max(j + 1);
                t.lines.push(format!("LOAD r{reg}, r{}", t.copy(*j)));
                c.regs = c.regs.max(reg + 1);
            }
            Rule::MustBlockObject(ObjRef::EventSubject) => return Ok(true),
            _ => {}
        }
    }
    Ok(false)
}

/// Emits `ADD_EFFECT` inside a single-member event-group loop loading the
/// triggering attacker into [`ATTACK_PLAYER_REG`] (CR 509.1c, 603.2, 608.2h).
pub(super) fn emit_event_subject_add(
    o: &str,
    (part, dur): (usize, u16),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let reg = ATTACK_PLAYER_REG as u8;
    let mark = t.next;
    crate::routine::evmember::each(c, t, |c, t, m| {
        if t.held(c) > reg || t.next > reg {
            return Err("engine:effect X registers".into());
        }
        t.lines.push(format!("LOAD r{reg}, {m}"));
        c.regs = c.regs.max(reg + 1);
        t.lines.push(format!("ADD_EFFECT #{part}, {o}, #{dur}"));
        Ok(())
    })?;
    t.release(mark, c);
    Ok(())
}

/// The part of effect `x` for its rule `r` (CR 611.2c).
pub(super) fn rule_part(x: &Continuous, r: &Rule, st: &Subtypes) -> Result<EffectPart, Refusal> {
    if let Some(op) = crate::rule::effect_op(r) {
        return Ok(EffectPart::new(op, false));
    }
    let one = matches!(
        x.on,
        Recipient::Target(_) | Recipient::Objects(ObjSet::One(_))
    );
    if let Rule::MustAttackPlayer(_) = r {
        return if one {
            Ok(EffectPart::new(Op::Rule(ATTACK_PLAYER), true))
        } else {
            Err("engine:attack player effect set".to_owned())
        };
    }
    let mut from_regs = false;
    let check = match r {
        Rule::BlockedBy(_) if !one => return Err("engine:blocked by effect set".to_owned()),
        Rule::BlockExtra(_) if !one => return Err("engine:block extra effect set".to_owned()),
        Rule::NoCombatDamage if !one && !matches!(x.on, Recipient::Objects(ObjSet::EventGroup)) => {
            return Err("engine:no combat damage set".to_owned());
        }
        Rule::BlockedBy(by) => crate::combat::blocked_by_effect(by, st)?,
        Rule::BlockExtra(n) => crate::combat::block_extra_effect(*n),
        Rule::NoCombatDamage => crate::combat::no_combat_damage(),
        Rule::MustBlock if one => crate::combat::block_require(CheckScope::SelfOnly),
        Rule::MustBlock => match &x.on {
            Recipient::Live(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            }) => match crate::combat::plain_creatures_scope(filter) {
                Some(sc) => crate::combat::block_require(sc),
                None => return Err("engine:must block effect set".to_owned()),
            },
            _ => return Err("engine:must block effect set".to_owned()),
        },
        Rule::MustBlockObject(_) if !one => {
            return Err("engine:must block object effect set".to_owned());
        }
        Rule::MustBlockObject(ObjRef::Source) => crate::combat::block_object_effect(false),
        Rule::MustBlockObject(ObjRef::Target(_) | ObjRef::EventSubject) => {
            from_regs = true;
            crate::combat::block_object_effect(true)
        }
        Rule::MustBlockObject(_) => return Err("engine:must block object".to_owned()),
        Rule::MaxBlockers(_) => return Err("engine:max blockers not built".to_owned()),
        Rule::MinBlockers(_) => return Err("engine:min blockers not built".to_owned()),
        Rule::CantBlockMatching(gx_ir::filter::Filter::SameObject(ObjRef::Source)) if one => {
            crate::combat::cant_block_source_effect()
        }
        Rule::CantBlockMatching(_) => return Err("engine:cant block by effect".to_owned()),
        _ => return Err(crate::rule::refusal(r, "effect")),
    };
    let mut p = EffectPart::new(Op::Rule(0), from_regs);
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
