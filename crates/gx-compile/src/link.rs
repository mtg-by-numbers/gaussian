//! `gx-compile::link`: linking one game's program from card IR.
//!
//! Empty by decision: this crate has no `gx-front` edge (a lowered card) and
//! no `gx-view` edge (a program), so the link lives in
//! `gx-bench::real_cmdr::link` beside the Commander decks: a pool loaded once
//! per process, each game's lists resolved and checked there, and only their
//! cards compiled into one program (at most 1,023 cards).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
