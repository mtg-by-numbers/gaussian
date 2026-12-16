//! `gx-compile::effects::live`: a rules-only effect over a live set
//! (`Recipient::Live`, CR 611.2c).
//!
//! "Creatures your opponents control attack this turn if able" changes no
//! characteristic, so its affected set is not locked as it resolves: it is
//! whatever matches when the rule is checked. Its record has no scope; each
//! part carries the five tests of the layer walk's filter ([`Scope`]), as a
//! static's does, read at every walk until the end of the turn (CR 514.2).
//! A set that needs a program filter beside them ("creatures without
//! flying") is not served and refuses by name.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::EffectPart;
use crate::filter::{Refusal, Subtypes};
use crate::statics::Scope;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::ObjSet;

/// `ADD_EFFECT` duration code for `d` (`ce::dur::*`, CR 611.2a, 611.2b).
///
/// "While it has a counter" also carries the counter's id in the high byte
/// (`ce::dur::WHILE_COUNTER`, CR 611.2b, 122.1).
pub(super) fn dur_code(d: gx_ir::continuous::Duration) -> Result<u16, Refusal> {
    use gx_ir::continuous::Duration as D;
    Ok(match d {
        D::WhileAffectedHasCounter(k) => {
            super::WHILE_COUNTER | u16::from(crate::routine::counter::of(k)?) << 8
        }
        D::EndOfTurn => super::END_OF_TURN,
        D::Indefinite => super::INDEFINITE,
        D::UntilYourNextTurn => super::UNTIL_YOUR_NEXT_TURN,
        D::WhileSourceOnBattlefield => super::WHILE_ON_BATTLEFIELD,
        D::WhileYouControlSource => super::WHILE_CONTROLLED,
        D::WhileSourceTapped => super::WHILE_TAPPED,
    })
}

/// `ADD_EFFECT` scoped to the set register recorded by an earlier effect
/// (`ObjSet::Moved(k)`, CR 608.2c, 611.2c).
pub(super) fn moved_set(
    x: &Continuous,
    k: u8,
    part: usize,
    dur: u16,
    c: &mut crate::routine::Compiled,
    t: &mut crate::routine::Text<'_>,
) -> Result<(), Refusal> {
    let reg = crate::routine::sacrifice::moved_reg(k, t)?;
    crate::layout::copy::line(x, c, t)?;
    super::emit_pump(x, c, t)?;
    let a = part as u16 | ((u16::from(reg) + 1) << 8);
    t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
    Ok(())
}

/// `ADD_EFFECT` of a live effect: no locked set, the part's own scope.
pub(super) fn line(part: usize, dur: u16, t: &mut crate::routine::Text<'_>) {
    let a = part as u16 | super::LIVE_SCOPE;
    t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
}

/// `parts` of the effect `x`, each given its scope when `x` is live; a locked
/// effect's are returned as they are.
pub(super) fn scope(
    x: &Continuous,
    st: &Subtypes,
    mut parts: Vec<EffectPart>,
) -> Result<Vec<EffectPart>, Refusal> {
    let Recipient::Live(set) = &x.on else {
        return Ok(parts);
    };
    // CR 611.2c: only a change of the rules reads its objects live.
    if !x.changes.iter().all(|c| matches!(c, Change::Rule(_))) {
        return Err("engine:live effect changes".to_owned());
    }
    let sc = of(set, st)?;
    for p in &mut parts {
        p.live = Some(sc);
    }
    Ok(parts)
}

/// The scope of a live battlefield set: the five tests alone.
fn of(set: &ObjSet, st: &Subtypes) -> Result<Scope, Refusal> {
    let sc = crate::statics::scope(&gx_ir::statics::Scope::Objects(set.clone()), st, true)?;
    if sc.prog.is_some() || sc.self_only || sc.attached {
        return Err("engine:live effect filter".to_owned());
    }
    Ok(sc)
}
