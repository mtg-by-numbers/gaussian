// group: DepartedHostRead + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::departed_host_read`: engine point for an
//! attachment whose ability reads its host's controller, host-filter state or
//! enchanted player after the attachment (and its host) left the battlefield
//! (`gx-core::act::lki::read`; CR 608.2h). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS`
//! name on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    DepartedHostRead;
    /// A departed source's `prop::ATTACHED`, host-filter and player-host reads
    /// lose a host that also left (or a departed Aura's player host) (wrong,
    /// CR 608.2h).
    DepartedHostAttachedLost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DepartedHostAttachedLost, "departed-host-attached-lost")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DepartedHostAttachedLost,
    &["608.2h"],
    &[
        "a-real-aura-trigger-damages-controller-of-host-bounced-with-it",
        "a-real-aura-trigger-damages-controller-when-both-are-destroyed",
        "a-real-aura-trigger-uses-hosts-last-controller-when-both-leave",
        "a-real-aura-trigger-ignores-returned-host-as-new-object",
        "a-real-aura-on-a-player-still-creates-tokens-after-leaving",
        "a-real-curse-attack-trigger-still-draws-for-attacker-after-leaving",
        "a-real-bestow-aura-checks-departed-host-when-both-leave",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::DepartedHostAttachedLost, "gx-core::act")];
