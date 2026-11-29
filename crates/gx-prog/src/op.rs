//! `gx-prog::op`: the op set and its 8-byte encoding.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Placeholder so the smoke test has a type to touch; replaced by the design.
pub struct Placeholder;

// Program records from docs/hld/layouts/02-*.toml (tools/gen/layouts.py);
// generated at build time, never committed.
include!(env!("GX_GEN_LAYOUTS"));
