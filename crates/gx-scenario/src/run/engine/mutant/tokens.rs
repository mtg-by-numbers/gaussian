//! `gx-scenario::run::engine::mutant::tokens`: mutations for the card-table
//! word `token` (w7-token; CR 111.1, 111.2, 701.7a). Each compiles the word
//! wrongly (`program::tokens`): one token whatever the count, or the token
//! created under the next seat. The token made with no face (CR 111.3) is
//! the engine point `cr_111_token_points::FaceIgnored`. A fixture, never a
//! game.

group! {
    Tokens;
    /// "Create N tokens" creates one (CR 111.1, 701.7a: the specified
    /// number).
    CountIgnored,
    /// The token is created under the seat after its creator's (CR 111.2:
    /// the player who creates it owns and controls it).
    UnderNextSeat,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CountIgnored, &["111.1", "701.7a"]),
    (M::UnderNextSeat, &["111.2"]),
];

