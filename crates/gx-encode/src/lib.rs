//! `gx-encode`: named, hashed encoders from a seat view to fixed rows.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md),
//! [12-state-blob.md](../../../docs/hld/12-state-blob.md); crate graph and
//! module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! An encoder is described by a [`Schema`] (name, version, output blocks,
//! whether it reads hidden information) whose [`Schema::hash`] a net header
//! carries. It reads a [`SeatView`] (one seat's projection of the store) or,
//! for a hidden encoder only, the whole [`Board`], and writes into storage
//! the caller owns. A [`Registry`] holds encoders by name and resolves a net
//! header's (name, hash) against them. [`rows::Rows1`] is the reference
//! encoder; [`kit`] is the conformance kit every encoder passes.

#![forbid(unsafe_code)]

pub mod encoder;
pub mod facts;
pub mod kit;
mod kit_library;
pub mod registry;
pub mod rows;
pub mod schema;
pub mod templates;
pub mod view;

pub use encoder::{EncodeError, HiddenEncoder, Out, SeatEncoder};
pub use facts::{CardFacts, FaceFacts};
pub use registry::{Entry, RegisterError, Registry, ResolveError, Resolved};
pub use schema::{Block, Col, Elem, RowRef, Rows, Schema};
pub use templates::{AbilityTemplate, CardTemplates, TemplateKey, TemplateKind};
pub use view::{Board, FullView, Operand, Options, Pending, SeatView};
