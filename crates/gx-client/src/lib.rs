//! `gx-client`: the terminal client, the browser client and the gorge client adapter.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod adapter;
pub mod term;
pub mod wasm;
