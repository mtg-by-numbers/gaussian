// group: BanKept + HOMES + SCOPED + POINTS
//! Wrong engines for a ban on casting about a value its effect keeps, a name or a mana value (CR 101.2,
//! 608.2h, 611.2d), docs/hld/16-scenarios.md, "Engine points". Compiled in a debug build only.

group! {
    BanKept;
    /// A ban on the spells with one mana value is on every spell (CR 202.3).
    KeptManaValueUnread,
    /// The names of a Room that is a creature count as its first one alone (CR 709.5).
    KeptNamesFirstOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::KeptManaValueUnread, "ban-of-a-mana-value-unread")];

/// The wrong lowering each variant turns on.
pub(super) const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::KeptNamesFirstOnly => Some("ban-of-names-keeps-the-first"),
        M::KeptManaValueUnread => None,
    }
}

/// None is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::KeptManaValueUnread,
        &["101.2"],
        &["a-real-creature-keeps-opponents-from-spells-of-the-mana-value-of-a-spell-cast"],
    ),
    (
        M::KeptNamesFirstOnly,
        &["101.2"],
        &["a-real-creature-returns-a-room-and-both-its-names-are-barred"],
    ),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::KeptManaValueUnread, "gx-core::control::cast::ban"),
    (M::KeptNamesFirstOnly, "gx-compile::effects::seat"),
];
