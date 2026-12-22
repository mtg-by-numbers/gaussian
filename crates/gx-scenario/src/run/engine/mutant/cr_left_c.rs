// group: CrLeftC + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_left_c`: a wrong engine of its own
//! for ids of CR 601, 603 and 702 that earlier batches left open (#4806; one
//! id per kill, #3507). Each variant is an engine point behind
//! `gx_state::mutant::on("name")` (`POINTS`) or a compile toggle (`toggle`,
//! read by `cr_compile`'s `compile_toggle`) that breaks the one rule and
//! nothing else its scenario cites. Debug builds only.

group! {
    CrLeftC;
    /// A prevented, zero-damage row still triggers a damage trigger (wrong,
    /// CR 603.2g).
    PreventedDamageTriggers,
    /// "That player" of a damage trigger is the damage source's controller,
    /// not the player dealt the damage (wrong, CR 702.115a).
    DamageEventPlayerIsSource,
    /// Every myriad token attacks the defending player, not the opponent it
    /// was made for (wrong, CR 702.116a).
    MyriadTokensAttackDefender,
    /// Skulk is lost against a blocker of equal power (wrong, CR 702.118a).
    SkulkBlockedByLessOnly,
    /// A boast ability has no once-each-turn limit (wrong, CR 702.142a).
    BoastOnceEachTurnDropped,
    /// The "For Mirrodin!" trigger waits for the Equipment's attack, not its
    /// entry (wrong, CR 702.163a).
    ForMirrodinOnAttack,
    /// The job select trigger waits for the Equipment's attack, not its entry
    /// (wrong, CR 702.182a).
    JobSelectOnAttack,
    /// A proposed spell with no legal target is judged legal to cast (wrong,
    /// CR 601.2e).
    CastableTargetsUnchecked,
    /// The card to be cast is judged as a card, so a protection quality that
    /// names spells leaves the protected permanent a target (wrong, CR
    /// 702.16b).
    ProposedSpellIsACard,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PreventedDamageTriggers, "prevented-damage-triggers"),
    (M::DamageEventPlayerIsSource, "damage-event-player-is-source"),
    (M::SkulkBlockedByLessOnly, "skulk-blocked-by-less-only"),
    (M::CastableTargetsUnchecked, "castable-targets-unchecked"),
    (M::ProposedSpellIsACard, "proposed-spell-is-a-card"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PreventedDamageTriggers,
        &["603.2g"],
        &["a-fully-prevented-hit-fires-no-damage-trigger"],
    ),
    (
        M::DamageEventPlayerIsSource,
        &["702.115a"],
        &["an-ingest-creature-exiles-the-top-card-of-the-library"],
    ),
    (
        M::MyriadTokensAttackDefender,
        &["702.116a"],
        &["a-real-myriad-creature-makes-a-token-for-each-other-opponent"],
    ),
    (
        M::SkulkBlockedByLessOnly,
        &["702.118a"],
        &["skulk-is-an-evasion-ability", "skulk-twice-not-blocked-by-greater-power"],
    ),
    (
        M::SkulkBlockedByLessOnly,
        &["702.118b"],
        &["a-real-skulk-creature-is-blocked-by-an-equal-power-creature"],
    ),
    (
        M::BoastOnceEachTurnDropped,
        &["702.142a"],
        &["a-real-boast-creature-activates-only-after-attacking-once-per-turn"],
    ),
    (
        M::ForMirrodinOnAttack,
        &["702.163a"],
        &["a-real-for-mirrodin-equipment-makes-a-rebel-and-attaches"],
    ),
    (
        M::JobSelectOnAttack,
        &["702.182a"],
        &["a-real-job-select-equipment-makes-a-hero-and-attaches"],
    ),
    (
        M::CastableTargetsUnchecked,
        &["601.2e"],
        &["a-spell-with-no-legal-target-is-not-castable"],
    ),
    (
        M::ProposedSpellIsACard,
        &["702.16b"],
        &["a-protection-from-coloured-spells-leaves-no-target-to-cast-at"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PreventedDamageTriggers, "gx-core::trigger"),
    (M::DamageEventPlayerIsSource, "gx-core::trigger"),
    (M::MyriadTokensAttackDefender, "gx-compile::mech::myriad"),
    (M::SkulkBlockedByLessOnly, "gx-core::control::combat"),
    (M::BoastOnceEachTurnDropped, "gx-front::lower::ability"),
    (M::ForMirrodinOnAttack, "gx-front::lower::mech"),
    (M::JobSelectOnAttack, "gx-front::lower::mech"),
    (M::CastableTargetsUnchecked, "gx-core::control::cast"),
    (M::ProposedSpellIsACard, "gx-core::control::cast"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::MyriadTokensAttackDefender => Some("myriad-tokens-attack-defender"),
        M::BoastOnceEachTurnDropped => Some("boast-once-each-turn-dropped"),
        M::ForMirrodinOnAttack => Some("for-mirrodin-on-attack"),
        M::JobSelectOnAttack => Some("job-select-on-attack"),
        _ => None,
    }
}
