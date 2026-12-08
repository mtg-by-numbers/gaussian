// group: Rules305Basic + SCOPED
//! `gx-scenario::run::engine::mutant::rules_scn_305_basic`: the wrong card
//! table for a basic land type's intrinsic mana ability (CR 305.6). It reads
//! the def's subtypes wrongly (`program::mana::basic_abilities`). A fixture,
//! never a game.

group! {
    Rules305Basic;
    /// A basic land type grants no mana ability: a land typed Forest with no
    /// printed ability adds nothing (CR 305.6 broken).
    IntrinsicManaDropped,
}

/// No mutation here is rule-wide: it applies to scenarios of a land typed by
/// its subtype alone.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::IntrinsicManaDropped,
    &["305.6"],
    &["a-basic-land-type-gives-its-mana-ability"],
)];
