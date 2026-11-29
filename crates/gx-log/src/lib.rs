//! `gx-log`: event logs and replays.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod log;
pub mod replay;
