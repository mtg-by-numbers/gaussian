//! `gx-compile::effects::chosen`: "becomes the creature type of your choice" as a resolved effect
//! (CR 205.3m, 608.2d, 613.1d): one layer-4 part, `SetCreatureTypes`, or `AddSubtypes` for "in
//! addition to its other types" (CR 205.1b), read from the record's registers, which the effect loads from the register `CHOOSE_VALUE` wrote the subtype id to
//! (`routine::choose_type`) just before its `ADD_EFFECT`.

use super::dynamic::x_pump;
use super::{END_OF_TURN, EffectPart, INDEFINITE, X_REGS};
use crate::filter::{Refusal, Subtypes};
use crate::routine::{Compiled, Text};
use crate::statics::Op;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;

/// Whether the change `x` of a resolved effect sets the creature types to the chosen one, or adds
/// it. The release may mark an added one characteristic-defining, which an effect's never is.
fn of_choice(x: &Cda) -> bool {
    x.change == CdaChange::AddChosenType || (x.change == CdaChange::SetChosenType && !x.cda)
}

/// Whether `x` sets the creature types to the chosen one, or adds it.
pub(crate) fn reads(x: &Continuous) -> bool {
    x.changes
        .iter()
        .any(|c| matches!(c, Change::Cda(x) if of_choice(x)))
}

/// Whether `x` loads the registers its part reads: a doubling, an X pump or the chosen type.
pub(super) fn needs_regs(x: &Continuous, doubles: bool) -> Result<bool, Refusal> {
    Ok(doubles || x_pump(x)?.is_some() || reads(x))
}

/// The part of a `Cda` change `x`; `regs` are the registers its effect loads, `None` when it loads
/// none.
pub(super) fn cda_part(
    x: &Cda,
    regs: Option<(u8, u8)>,
    st: &Subtypes,
) -> Result<EffectPart, Refusal> {
    if !of_choice(x) {
        let op = crate::cda::effect_op(x, st)?.ok_or("engine:effect change")?;
        return Ok(EffectPart::new(op, false));
    }
    regs.ok_or("engine:chosen type before choice")?;
    // Wrong compile (CR 205.1b): the added type is the one the source chose as it entered.
    if x.change == CdaChange::AddChosenType && crate::toggle::on("chosen-type-add-of-entry") {
        return Ok(EffectPart::new(Op::AddChosenType, false));
    }
    // Wrong compile (CR 205.3m): the chosen type replaces nothing.
    if x.change == CdaChange::AddChosenType || crate::toggle::on("chosen-type-set-adds") {
        return Ok(EffectPart::new(Op::AddSubtypes(0), true));
    }
    Ok(EffectPart::new(Op::SetCreatureTypes(0), true))
}

/// Loads the chosen type's id into the first X register, the second 0.
pub(super) fn load(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (rp, rt) = X_REGS;
    let from = crate::routine::choose_type::reg(t).ok_or("engine:chosen type before choice")?;
    if from >= rp || t.held(c) > rp || t.next > rp {
        return Err("engine:effect X registers".into());
    }
    // Wrong compile (CR 608.2d): the choice lands in the second register.
    let (a, b) = if crate::toggle::on("chosen-type-register-swapped") {
        ("#0".to_owned(), format!("r{from}"))
    } else {
        (format!("r{from}"), "#0".to_owned())
    };
    t.lines.push(format!("LOAD r{rp}, {a}"));
    t.lines.push(format!("LOAD r{rt}, {b}"));
    c.regs = c.regs.max(rt + 1);
    Ok(())
}

/// The duration code `dur` of `x`.
pub(super) fn duration(dur: u16, x: &Continuous) -> u16 {
    // Wrong compile (CR 514.2, 611.2a): "until end of turn" lasts with no end.
    if dur == END_OF_TURN && crate::toggle::on("chosen-type-indefinite") && reads(x) {
        INDEFINITE
    } else {
        dur
    }
}
