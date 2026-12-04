//! `gx-compile::combat`: rules that tax attacking or blocking (CR 508.1g-508.1h, 509.1d), as combat checks.
//!
//! A [`Rule::AttackTax`] or [`Rule::BlockTax`] is not a layer part: it is one
//! [`Check`] of the face's [`Row::combat`](crate::layout::Row::combat), which
//! a program serves through `Program::combat_checks` and the declare frames
//! read (508 "Attack costs", 509 "Block costs"). The static's scope must be
//! every creature, the one scope a tax serves: the check's own scope says
//! which attackers or blockers it covers (the taxed seat and, when the card
//! says so, its planeswalkers, CR 508.1h; every blocker, CR 509.1d).
//!
//! A tax's game-state condition ("as long as this is untapped", "as long as
//! this is attacking", CR 611.3a) rides on the check's
//! [`flags`](gx_prog::combat::flags), read at the declaration: a check carries
//! no layer condition, so a tax that would need one has it here or not at all.
//!
//! Refusals, one kind each: any other static scope (`engine:combat tax
//! scope`), a cost the served [`Pips`] cannot hold, `{X}` or a hybrid or
//! Phyrexian symbol (`engine:combat tax cost`), and a tax on a static with any
//! other game-state condition (`engine:combat tax condition`: no check flag
//! serves it, so a conditional tax would be charged always).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), [10-combat.md](../../../docs/hld/10-combat.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::layout::types;
use crate::statics::{Rel, Scope};
use gx_ir::cost::ManaCost;
use gx_ir::rule::Rule;
use gx_prog::combat::{Check, Kind, Scope as CheckScope};
use gx_prog::spell::Pips;

/// Whether `x` is a tax on declaring attackers or blockers, and so a combat
/// check rather than a layer part.
pub const fn is_tax(x: &Rule) -> bool {
    matches!(x, Rule::AttackTax { .. } | Rule::BlockTax(_))
}

/// Whether `sc` is every creature (or creatures, the battlefield, any
/// controller): the one scope a tax serves.
fn every_creature(sc: &Scope) -> bool {
    !sc.self_only
        && !sc.attached
        && !sc.other
        && sc.ctl == Rel::Any
        && sc.prog.is_none()
        && (sc.types_any == 0 || sc.types_any & types::CREATURE != 0)
}

/// The served cost of a tax: the pips, refusing what [`Pips`] cannot hold
/// (the compile's `layout::pips` drops `{X}` and the side-list).
fn pips(c: &ManaCost) -> Result<Pips, Refusal> {
    if c.x > 0 || !c.flex.is_empty() {
        return Err("engine:combat tax cost".to_owned());
    }
    Ok(crate::layout::pips(c))
}

/// The combat check a tax `x` over the static scope `sc` compiles to
/// (CR 508.1g-508.1h, 509.1d), gated by `flags` (CR 611.3a).
pub fn check(x: &Rule, sc: &Scope, flags: u8) -> Result<Check, Refusal> {
    let (kind, scope, cost) = match x {
        Rule::AttackTax { cost, walkers } => (
            Kind::AttackCost,
            if *walkers {
                CheckScope::AttackingYouOrYours
            } else {
                CheckScope::AttackingYou
            },
            *cost,
        ),
        Rule::BlockTax(cost) => (Kind::BlockCost, CheckScope::AllCreatures, *cost),
        _ => return Err("engine:combat tax scope".to_owned()),
    };
    if !every_creature(sc) {
        return Err("engine:combat tax scope".to_owned());
    }
    Ok(Check {
        kind,
        scope,
        flags,
        pips: pips(&cost)?,
    })
}
