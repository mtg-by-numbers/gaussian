// group: EngGrantedMechanic + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_granted_mechanic`: the wrong compile
//! of a keyword mechanic that is a triggered ability and is granted (CR 113.10,
//! 113.10b, 603.4, 603.10a). A variant is a one-line wrong branch in `gx-front`
//! behind `toggle::on("name")`, turned on while the scenario's `oracle` card
//! table is built ([`toggle`] names it).

group! {
    EngGrantedMechanic;
    /// A granted mechanic's trigger has an empty body: it fires and does
    /// nothing (wrong, CR 113.10, 613.1f).
    GrantedMechanicBodyDropped,
    /// Evolve's intervening "if" is dropped: every creature that enters
    /// triggers a counter, whatever its size against the creature that has it
    /// (wrong, CR 702.100a, 603.4).
    EvolveIfDropped,
    /// A granted toxic carries no value byte, so the grantee has `kw::TOXIC`
    /// and adds 0 poison counters (wrong, CR 702.164a, 702.164b, 613.1f).
    GrantedToxicNoValue,
    /// A granted `toxic N` lowers as `toxic 1`, whatever `N` is (wrong,
    /// CR 702.164a, 702.164b).
    GrantedToxicAlwaysOne,
    /// A granted outlast is not sorcery speed: it is offered with a spell on
    /// the stack (wrong, CR 702.107a, 602.5d).
    GrantedOutlastAnySpeed,
    /// A granted phasing gives haste instead (wrong, CR 702.26a, 613.1f).
    GrantedPhasingIsHaste,
    /// A presentation wrapper on a granted triggered ability is kept instead of
    /// unwrapped, so the ability is never granted (wrong, CR 207.2c, 603.1).
    GrantedPresentationKept,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GrantedMechanicBodyDropped,
        &["702.93a", "702.100a", "702.135a"],
        &[
            "a-real-static-undying-grant-returns-a-creature-once",
            "a-real-evolve-grant-compares-with-the-creature-that-has-it",
            "a-real-spell-grants-afterlife-to-two-creatures-that-die-together",
        ],
    ),
    (
        M::GrantedMechanicBodyDropped,
        &["702.112a"],
        &["a-real-creature-gives-renown-and-a-creature-is-renowned-after-its-first-hit"],
    ),
    (
        M::GrantedMechanicBodyDropped,
        &["702.123a"],
        &["a-real-creature-gives-fabricate-and-a-creature-that-is-gone-makes-a-servo"],
    ),
    (
        M::GrantedMechanicBodyDropped,
        &["702.92a"],
        &["a-real-creature-gives-each-equipment-that-enters-living-weapon"],
    ),
    (
        M::EvolveIfDropped,
        &["702.100a"],
        &["a-real-evolve-grant-compares-with-the-creature-that-has-it"],
    ),
    (
        M::GrantedToxicNoValue,
        &["702.164a", "702.164b", "702.164c", "613.1f", "120.3g"],
        &[
            "a-real-aura-grants-toxic-two-for-combat-damage",
            "a-real-instant-grants-flying-and-toxic-until-end-of-turn",
            "a-real-activated-grant-adds-toxic-to-toxic-creatures-only",
            "a-real-lord-grants-toxic-to-other-rats-you-control-only",
        ],
    ),
    (
        M::GrantedToxicAlwaysOne,
        &["702.164a", "702.164b"],
        &["a-real-aura-grants-toxic-two-for-combat-damage"],
    ),
    (
        M::GrantedOutlastAnySpeed,
        &["613.1f"],
        &["a-real-lord-grants-outlast-to-creatures-without-counters-at-sorcery-speed"],
    ),
    (
        M::GrantedPhasingIsHaste,
        &["702.26a", "613.1f"],
        &["a-real-aura-grants-phasing-and-the-creature-phases-out-at-untap"],
    ),
    (
        M::GrantedPresentationKept,
        &["207.2c", "603.1"],
        &["a-real-saga-chapter-grants-a-labelled-landfall-trigger"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GrantedMechanicBodyDropped, "gx-front::lower::grant"),
    (M::EvolveIfDropped, "gx-front::lower::mech::kw3::kw4"),
    (M::GrantedToxicNoValue, "gx-compile::layout::keyword"),
    (M::GrantedToxicAlwaysOne, "gx-front::lower::grant"),
    (M::GrantedOutlastAnySpeed, "gx-front::lower::grant"),
    (M::GrantedPhasingIsHaste, "gx-front::lower::grant"),
    (M::GrantedPresentationKept, "gx-front::lower::grant"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::GrantedMechanicBodyDropped => "granted-mechanic-body-dropped",
        M::EvolveIfDropped => "evolve-if-dropped",
        M::GrantedToxicNoValue => "granted-toxic-no-value",
        M::GrantedToxicAlwaysOne => "granted-toxic-always-one",
        M::GrantedOutlastAnySpeed => "granted-outlast-any-speed",
        M::GrantedPhasingIsHaste => "granted-phasing-is-haste",
        M::GrantedPresentationKept => "granted-presentation-kept",
    }
}
