//! `gx-view::repl_index`: kind-mask buckets for replacement effects.
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Not built yet: [`pull`] reports [`DeriveError::NotBuilt`]; its place in
//! the dependency order is [`crate::derive::SPECS`].

use crate::derive::{self, Buffer, DeriveError, Pull, Source, ViewId};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::ReplIndex;

/// Pulls the view current; reports [`DeriveError::NotBuilt`] until its refresh exists.
pub fn pull<G: Source + ?Sized, D: Buffer + ?Sized>(g: &G, d: &mut D) -> Result<Pull, DeriveError> {
    derive::pull(g, d, ID)
}
