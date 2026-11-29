//! `gx-state::event`: event kinds, write-sets, emit, event batches.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

// Event kinds, write-sets, facets and chars fields from docs/hld/spec/
// (tools/gen/events.py); generated at build time, never committed.
include!(env!("GX_GEN_EVENTS"));
