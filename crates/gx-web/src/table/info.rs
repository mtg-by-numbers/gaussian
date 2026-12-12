//! `gx-web::table::info`: what a table says of itself to its callers.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use gx_view::ce::part::Program;

use crate::board::Names;
use crate::table::Table;

impl<P: Program> Table<P> {
    /// Seat names: the human seat's `You`, else `Seat 0..3`.
    pub fn seat_names(&self) -> &[String] {
        &self.seat_names
    }

    /// Turn starts (sequence numbers of `turn` events).
    pub fn turn_starts(&self) -> &[i64] {
        &self.turn_starts
    }

    /// Turns begun.
    pub fn turn(&self) -> i64 {
        self.board.head[3]
    }

    /// The human seat's board names and ids (for event lines).
    pub fn lookup(&self) -> Names<'_> {
        self.names()
    }
}
