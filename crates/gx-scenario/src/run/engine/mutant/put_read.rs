// group: PutRead + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::put_read`: the wrong compile of the steps that read the
//! permanent a card put from the hand became (CR 118.12, 608.2c, 400.7); debug builds only.

group! {
    PutRead;
    /// The steps after the put find no permanent (wrong, CR 608.2c, 400.7).
    PutFromHandUnread,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PutFromHandUnread => "put-from-hand-unread",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PutFromHandUnread,
    &["118.12"],
    &[
        "a-real-creature-put-from-hand-attacks-and-is-sacrificed",
        "a-real-creature-put-attacking-returns-to-the-hand",
        "a-real-equipment-attaches-to-the-creature-it-put",
        "a-real-artifact-put-from-hand-gets-its-counters",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::PutFromHandUnread, "gx-compile::routine::put_from_hand")];
