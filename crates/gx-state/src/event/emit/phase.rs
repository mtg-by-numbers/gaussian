//! The phasing folds (CR 702.26, 502.1; cr2-seams stub): `PhaseOut` and
//! `PhaseIn` give exactly what an unfolded kind gives today,
//! [`EmitError::Unsupported`], and change nothing. The status lane replaces
//! the body (a slot status bit, `status::PHASED_OUT`; no new kind and no
//! store layout change) and adds the kinds to `FOLDED`.

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    /// Folds `PhaseOut` or `PhaseIn` (`kind`): not built yet.
    pub(super) fn fold_phase(
        &mut self,
        kind: K,
        _ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        Err(EmitError::Unsupported(kind))
    }
}
