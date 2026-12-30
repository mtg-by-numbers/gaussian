// group: BlockedBySome + HOMES + SCOPED + POINTS
//! Engine points: an attacker that exactly one creature must block, or that every creature of the defending player
//! has to (CR 509.1b, 509.1c), behind `gx_state::mutant::on("name")` in a debug build
//! (docs/hld/16-scenarios.md, "Engine points").

group! {
    BlockedBySome;
    /// No creature has to be blocked by exactly one creature (wrong, CR 509.1c).
    ExactlyOneUnread,
    /// A second creature blocking does not break the exactly-one requirement (wrong, CR 509.1c).
    AtLeastOne,
    /// All untapped creatures of the defending player are enough to block it (wrong, CR 509.1b).
    OnlyAllUntapped,
    /// A half-made block of a taxed minimum-two attacker demands a free partner (wrong, CR 509.1c-d).
    TaxedMinNeedsFreePartner,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExactlyOneUnread, "blocked-by-exactly-one-unread"),
    (M::AtLeastOne, "blocked-by-at-least-one"),
    (M::OnlyAllUntapped, "blocked-only-by-all-untapped"),
    (M::TaxedMinNeedsFreePartner, "taxed-min-needs-free-partner"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ExactlyOneUnread, &["509.1c"], &["a-real-creature-and-its-copies-each-have-to-be-blocked-by-one-creature-alone"]),
    (M::AtLeastOne, &["509.1c"], &["a-real-pride-copies-for-defending-player-only-and-cannot-be-double-blocked"]),
    (M::OnlyAllUntapped, &["509.1b"], &["a-real-creature-is-unblockable-while-one-creature-of-the-defender-is-tapped"]),
    (
        M::TaxedMinNeedsFreePartner,
        &["509.1c", "509.1d"],
        &[
            "a-real-exactly-one-attacker-still-allows-voluntarily-double-blocking-a-taxed-menace-attacker",
            "a-real-exactly-one-attacker-allows-blocking-a-taxed-menace-attacker-first",
            "a-real-exactly-one-attacker-allows-voluntarily-blocking-a-taxed-all-blocker-attacker",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExactlyOneUnread, "gx-core::control::combat"),
    (M::AtLeastOne, "gx-core::control::combat::solver"),
    (M::OnlyAllUntapped, "gx-core::control::combat"),
    (M::TaxedMinNeedsFreePartner, "gx-core::control::combat::solver"),
];
