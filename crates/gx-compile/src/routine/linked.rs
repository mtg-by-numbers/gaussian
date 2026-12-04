//! `gx-compile::routine::linked`: the cards a source's ability linked in exile
//! (CR 607.1, 607.2a). Seam stub (CORE-1): CORE-2 fills it.

use crate::filter::{Lit, Refusal};

/// The test of `Filter::ExiledWith { link }`: not built.
pub(crate) fn exiled_with(_link: u8) -> Result<Lit, Refusal> {
    Err("engine:exiled with not built".into())
}
