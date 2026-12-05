//! `emit`'s fold dispatch over the store (03 "Algorithms"; P5): the kinds
//! a game emits most outside the control kinds (`Tap`, `Untap`, `StepBegin`
//! but the beginning of combat's, `StepEnd`, `AddMana`, `SpendMana`,
//! `EmptyPool`) each fold through a `Regions` only their own arm sees, so
//! the compiler keeps the few fields the fold reads instead of writing all
//! forty to the stack; every other kind folds through [`Regions::fold`],
//! out of line, as before.
//!
//! The same fold runs either way: [`Regions::fold`]'s set-tail sweep is
//! `Swept::Nothing` for every kind dispatched here (`Regions::swept` names
//! none of them), so it is [`Regions::fold_kind`]'s arm for the kind.

use super::*;

/// Folds `ev`, of kind `kind`, into `g` (`Regions::fold`'s answer).
#[inline(always)]
pub(super) fn fold<G: EmitStore + ?Sized>(
    g: &mut G,
    kind: K,
    ev: &Event,
    payload: &[u16],
) -> Result<(ObjRef, Touched), EmitError> {
    match kind {
        K::Tap => g.regions().fold_tap(ev, true),
        K::Untap => g.regions().fold_tap(ev, false),
        K::StepEnd => g.regions().fold_step(ev, false),
        K::StepBegin if ev.c() != combat::BEGIN_COMBAT => g.regions().fold_step(ev, true),
        K::AddMana => g.regions().fold_add_mana(ev),
        K::SpendMana => g.regions().fold_spend_mana(ev),
        K::EmptyPool => g.regions().fold_empty_pool(ev),
        _ => fold_cold(g, kind, ev, payload),
    }
}

/// Every other kind: one `Regions`, folded out of line.
#[inline(never)]
fn fold_cold<G: EmitStore + ?Sized>(
    g: &mut G,
    kind: K,
    ev: &Event,
    payload: &[u16],
) -> Result<(ObjRef, Touched), EmitError> {
    g.regions().fold(kind, ev, payload)
}
