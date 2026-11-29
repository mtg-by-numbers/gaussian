//! `gx-scenario::run::engine::mutant::tokens`: mutations for the card-table
//! word `token` (w7-token; CR 111.1, 111.2, 111.3, 701.7a). Each compiles
//! the word wrongly (`program::tokens`): one token whatever the count, the
//! token created under the next seat, or the token created with no face.
//! A fixture, never a game.

use super::Mutation;

/// One wrong engine for token making from card words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenWord {
    /// "Create N tokens" creates one (CR 111.1, 701.7a: the specified
    /// number).
    CountIgnored,
    /// The token is created under the seat after its creator's (CR 111.2:
    /// the player who creates it owns and controls it).
    UnderNextSeat,
    /// The token has no face: none of the characteristics the effect
    /// defines (CR 111.3).
    FaceIgnored,
}

impl Mutation {
    /// Whether this is the token-word mutation `w`.
    pub(in crate::run::engine) fn is_token(self, w: TokenWord) -> bool {
        self == Mutation::Tokens(w)
    }
}
