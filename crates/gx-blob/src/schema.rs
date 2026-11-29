//! `gx-blob::schema`: the canonical state blob: schema.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

// State blob records from docs/hld/layouts/12-*.toml (tools/gen/layouts.py);
// generated at build time, never committed.
include!(env!("GX_GEN_LAYOUTS"));
