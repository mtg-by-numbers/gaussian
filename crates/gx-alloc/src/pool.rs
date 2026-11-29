//! `gx-alloc::pool`: memory pools over jemalloc: store slabs, node slabs, bump
//! arenas, rings.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md), "LLD / Data"
//! and "Algorithms"; module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
