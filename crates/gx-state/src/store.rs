//! `gx-state::store`: store and derived layouts, facets, slots, ObjRef, store records and pools.
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Placeholder for the store header (line 0 of the hot region). Its real
/// fields come from the byte layout in `docs/hld/layouts/` (protected).
#[repr(C, align(64))]
#[derive(Clone, Copy)]
pub struct HeaderPlaceholder {
    _line: [u8; 64],
}

impl HeaderPlaceholder {
    /// A zeroed header.
    pub const ZERO: Self = Self { _line: [0; 64] };
}

// Store and derived records from docs/hld/layouts/ (tools/gen/layouts.py), one
// module per owner doc; generated at build time, never committed.
include!(env!("GX_GEN_LAYOUTS"));
