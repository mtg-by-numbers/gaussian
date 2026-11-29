//! `gx-scenario::run::engine::mutant::copies`: the mutations of copies (CR 707.2, 707.10).
//! A fixture, never a game.

family! {
    Copies;
    /// A token copy takes none of the copiable values: the card table's
    /// `CREATE_TOKEN_COPY` makes a blank token (CR 707.2).
    CopyValuesLost,
    /// A spell copy is never made: the card table's `COPY_STACK_OBJECT`
    /// does nothing (CR 707.10, 707.10c).
    SpellCopyLost,
}

/// This family's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CopyValuesLost, &["707.2"]),
    (M::SpellCopyLost, &["707.10", "707.10c"]),
];
