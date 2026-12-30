// group: AddedCombat + HOMES + SCOPED + POINTS
//! Engine points: effects that say which creatures alone can attack (CR 508.1c, 611.2c), behind `gx_state::mutant::on("name")` in a debug build
//! (docs/hld/16-scenarios.md, "Engine points").

group! {
    AddedCombat;
    /// No effect says which creatures alone can attack (wrong, CR 508.1c, 700.3).
    OnlyTheseAttackUnread,
    /// Of two effects that say which creatures alone can attack, one is enough (wrong, CR 508.1c, 700.3).
    OnlyTheseAttackOfAnyEffect,
    /// `MaxAttackersOnPermanent` (combat check 27) is not read when declaring attackers (wrong, CR 508.1c).
    MaxAttackersOnPermUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OnlyTheseAttackUnread, "only-these-attack-unread"),
    (
        M::OnlyTheseAttackOfAnyEffect,
        "only-these-attack-of-any-effect",
    ),
    (M::MaxAttackersOnPermUnread, "max-attackers-on-perm-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OnlyTheseAttackUnread,
        &["700.3"],
        &[
            "a-real-pile-of-creatures-alone-can-attack-this-turn",
            "a-real-pile-chosen-twice-lets-only-what-is-in-both-attack",
        ],
    ),
    (
        M::OnlyTheseAttackOfAnyEffect,
        &["700.3"],
        &["a-real-pile-chosen-twice-lets-only-what-is-in-both-attack"],
    ),
    (
        M::MaxAttackersOnPermUnread,
        &["508.5"],
        &["a-real-creature-caps-attackers-on-each-planeswalker-you-control-at-one"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OnlyTheseAttackUnread, "gx-core::control::combat"),
    (M::OnlyTheseAttackOfAnyEffect, "gx-core::control::combat"),
    (M::MaxAttackersOnPermUnread, "gx-core::control::combat"),
];
