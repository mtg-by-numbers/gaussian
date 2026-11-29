//! `gx-blob`: the canonical state blob.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! `no_std` and no `alloc`: [`schema`], [`codec`], [`canon`] and [`diff`]
//! write into the caller's buffers (12, "Cost and allocation").

#![no_std]
#![forbid(unsafe_code)]

pub mod canon;
pub mod codec;
pub mod diff;
pub mod redact;
pub mod schema;

pub use canon::{CanonError, Canonical};
pub use codec::{CodecError, Invalid, ObjectOrder, SlotOrder, StoreCodec};
pub use diff::{DiffError, Report};
