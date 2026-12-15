//! `gx-server`: seated sessions, the wire protocol and the game server.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md),
//! [13-multiplayer.md](../../../docs/hld/13-multiplayer.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod bot;
pub mod deal;
pub mod host;
pub mod json;
pub mod net;
pub mod posed;
pub mod real;
pub mod record;
pub mod sbagent;
pub mod search_settings;
pub mod session;
pub mod shadow;
pub mod spellbench;
pub mod table;
pub mod view;
pub mod wire;
