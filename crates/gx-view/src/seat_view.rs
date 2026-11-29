//! `gx-view::seat_view`: what each seat may know.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Not built yet: [`pull`] reports [`DeriveError::NotBuilt`]; its place in
//! the dependency order is [`crate::derive::SPECS`].

use crate::derive::{self, Buffer, DeriveError, Program, Pull, Source, ViewId, Work};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::SeatView;

/// Pulls the view current; reports [`DeriveError::NotBuilt`] until its refresh exists.
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}
