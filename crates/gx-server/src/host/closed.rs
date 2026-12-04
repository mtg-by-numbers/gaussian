//! `gx-server::host::closed`: why the host let a game go. The reason is
//! kept after the game is gone, so a seat still holding its key is told the
//! cause instead of being left to guess at a vanished game.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

/// Why the host let a game go ([`super::Host::closed`]). A seat still
/// holding the game's key is told it, so a refusal names the cause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closed {
    /// [`super::Host::reap`]: the game ended and no person held a seat.
    Over,
    /// [`super::Host::reap`]: a table waited out [`super::Caps::table`] creates
    /// for its decks.
    Stale {
        /// Creates that made a table while it waited.
        waited: u64,
    },
    /// A handler panicked acting for `seat`: the session is in doubt (it is
    /// restored on an `Err`, never on unwind), so no seat plays on.
    Panicked {
        /// The seat whose line was being handled.
        seat: u8,
        /// The panic's message, cut to [`PANIC_TEXT`] characters.
        why: String,
    },
    /// A table could not start, so no seat ever joined it.
    Unstarted(String),
}

/// How much of a panic's message a [`Closed::Panicked`] keeps: a refused
/// line is bounded by [`crate::net::Limits::line`].
pub const PANIC_TEXT: usize = 200;

/// The most game keys kept after their game is gone: a full host's seats
/// are all of them, with room for the games just before.
pub(super) const KEPT: usize = 128;

impl Closed {
    /// The reason as a seat is told it, after "game closed: ".
    pub fn reason(&self) -> String {
        match self {
            Self::Over => "reaped: the game ended and no person held a seat".into(),
            Self::Stale { waited } => {
                format!("reaped: the table waited {waited} creates for its decks")
            }
            Self::Panicked { seat, why } => {
                format!("seat {seat} handler panicked: {why}")
            }
            Self::Unstarted(why) => format!("the table could not start: {why}"),
        }
    }
}
