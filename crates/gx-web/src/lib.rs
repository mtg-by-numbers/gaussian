//! `gx-web`: an HTTP and Server-Sent-Events adapter that lets the
//! reference engine's browser client play one four-seat gaussian session
//! against bot seats.
//!
//! The adapter only translates. It reads the human seat's own session
//! messages (17's `update`, `decision`, `view`, `over`), writes them as the
//! reference client's frames and records, and turns the client's answers
//! back into option ids that `gx-server::session` checks like any seat's
//! answer. Card names come from the card data at run time, inside the
//! session's `defs`, and leave the server only for cards the seat may see.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client"; crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod art;
pub mod ask;
pub mod board;
pub mod book;
pub mod carddb;
pub mod decks;
pub mod demo;
pub mod files;
pub mod frames;
pub mod http;
pub mod lobby;
pub mod out;
pub mod pool;
pub mod reference;
pub mod serve;
pub mod table;
