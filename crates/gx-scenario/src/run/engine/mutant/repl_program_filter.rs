// group: ReplProgramFilter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::repl_program_filter`: the wrong compile
//! ([`toggle`]) and the engine point ([`POINTS`]) of a replacement entry that
//! names a compiled filter row (issue 2726; CR 614.1a, 609.7, 615.1).

group! {
    ReplProgramFilter;
    /// A replacement entry's program filter row is not tested: every object and
    /// every damage source passes it (wrong, CR 614.1, 615.1).
    ReplProgramFilterIgnored,
    /// "Another source you control" compiles without "another": the static's
    /// own permanent has its damage changed too (wrong, CR 609.7, 614.1a).
    ReplAnotherForgotten,
    /// A multiplier of combat damage compiles as one of all damage: a creature's
    /// other damage is changed too (wrong, CR 614.1a, 120.2).
    DamageEditKindDropped,
    /// "Prevent half that damage, rounded up" prevents the rounded-down half
    /// (wrong, CR 615.1).
    PreventHalfRoundedDown,
    /// An object that enters is read as it is in the zone it leaves, not as it
    /// would exist on the battlefield (wrong, CR 614.12).
    ReplEnteringReadFromZone,
    /// An entering object is read as printed, not as the battlefield makes it (wrong, CR 614.12).
    ReplEnteringReadPrinted,
    /// An entering object that copies another is read as its own printed face, not as the
    /// copied card (wrong, CR 616.1c, 614.12a, 707.5).
    ReplEnteringReadIgnoresCopy,
    /// An entering object that copies a permanent with copy exceptions is read without them,
    /// so an added type, subtype or colour is lost (wrong, CR 707.9b, 707.9d, 614.12).
    ReplEnteringReadDropsExceptions,
    /// A replacement's filter that asks "dealt damage by this permanent this turn"
    /// is tested without the damage pair, so no object ever passes it (wrong, CR 120.3, 614.1a).
    ReplDamagePairUnfilled,
    /// "Lands you control enter untapped" leaves the tapped mark an entering land
    /// already has (wrong, CR 614.1c, 616.1).
    ReplUntappedIgnored,
    /// A prevention that applies "during your turn" applies on every player's turn
    /// (wrong, CR 615.1, 500.1).
    ReplTurnGateIgnored,
    /// "If a creature an opponent controls would die, exile it instead" compiles as
    /// the nontoken-only row: an opponent's token dies as usual (wrong, CR 614.1a, 700.4).
    DiesRiderSparesTokens,
    /// "Exile it instead. When you do, create a token" makes the token in the
    /// modified event, as the older "and create" wording does: no trigger is
    /// pended, so nothing is ordered or responded to (wrong, CR 603.12, 603.7a).
    ReplReflexInEvent,
    /// A conditional battlefield replacement skips its condition gate and applies
    /// unconditionally (wrong, CR 615.1, 611.3a).
    ReplCondGateIgnored,
    /// "An opponent or a permanent an opponent controls" compiles as two entries, so
    /// damage redirected between them meets the effect twice (wrong, CR 614.5).
    ReplRecipientsSplit,
    /// "Prevent all but 1 of that damage" prevents 1 of it (wrong, CR 615.1).
    AllButPrevented,
    /// The row of an effect about "that player" forgets who they are: every player and what each controls
    /// is meant (wrong, CR 608.2c, 611.2c).
    MadeRowForgetsItsPlayer,
    /// "Equipped creature" in the source filter of a static is not read from the attachment, so no source
    /// passes (wrong, CR 301.5a, 614.1a).
    SourceRowForgetsItsHost,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReplProgramFilterIgnored, "repl-program-filter-ignored"),
    (M::PreventHalfRoundedDown, "prevent-half-rounded-down"),
    (M::ReplEnteringReadFromZone, "repl-entering-read-from-zone"),
    (M::ReplEnteringReadPrinted, "repl-entering-read-printed"),
    (M::ReplEnteringReadIgnoresCopy, "repl-entering-read-ignores-copy"),
    (M::ReplEnteringReadDropsExceptions, "repl-entering-read-drops-exceptions"),
    (M::ReplDamagePairUnfilled, "repl-damage-pair-unfilled"),
    (M::ReplUntappedIgnored, "repl-untapped-ignored"),
    (M::ReplTurnGateIgnored, "repl-turn-gate-ignored"),
    (M::ReplCondGateIgnored, "repl-cond-gate-ignored"),
    (M::ReplReflexInEvent, "repl-reflex-in-event"),
    (M::AllButPrevented, "all-but-prevented"),
    (M::MadeRowForgetsItsPlayer, "made-row-forgets-its-player"),
    (M::SourceRowForgetsItsHost, "source-row-forgets-its-host"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MadeRowForgetsItsPlayer,
        &["611.2c"],
        &["a-player-hit-once-is-dealt-double-damage-until-the-next-turn"],
    ),
    (
        M::SourceRowForgetsItsHost,
        &["614.1a"],
        &["an-equipment-doubles-the-damage-its-creature-deals"],
    ),
    (
        M::ReplCondGateIgnored,
        &["611.3a"],
        &["four-card-types-in-a-graveyard-double-noncombat-damage"],
    ),
    (
        M::ReplProgramFilterIgnored,
        &["614.1a"],
        &["a-real-another-source-you-control-deals-one-more-damage"],
    ),
    (
        M::ReplProgramFilterIgnored,
        &["615.1"],
        &["a-real-shield-against-enchanted-attackers-reads-the-attacker-as-it-is"],
    ),
    (
        M::ReplProgramFilterIgnored,
        &["615.5"],
        &["a-real-self-prevention-while-it-has-a-counter-stops-when-it-has-none"],
    ),
    (
        M::ReplProgramFilterIgnored,
        &["615.5"],
        &[
            "a-real-prevention-of-damage-you-deal-to-an-opponent-mills-each-opponent",
            "a-real-prevention-of-spell-damage-you-deal-to-an-opponent-makes-a-token-for-each-damage",
        ],
    ),
    (
        M::ReplAnotherForgotten,
        &["609.7"],
        &["a-real-another-source-you-control-deals-one-more-damage"],
    ),
    (
        M::DamageEditKindDropped,
        &["614.1a"],
        &["a-real-aura-doubles-only-combat-damage-of-the-enchanted-creature"],
    ),
    (
        M::PreventHalfRoundedDown,
        &["615.1"],
        &["a-real-creature-halves-damage-to-you-and-doubles-it-to-opponents"],
    ),
    (
        M::ReplEnteringReadFromZone,
        &["614.12"],
        &["a-real-artifact-makes-creatures-enter-tapped"],
    ),
    (
        M::ReplEnteringReadPrinted,
        &["614.12"],
        &[
            "a-real-effect-making-lands-creatures-taps-an-entering-land",
            "a-real-permanent-taps-an-opponents-land-that-another-effect-makes-a-creature",
            "a-creature-given-a-chosen-creature-type-reveals-a-card-of-that-type",
        ],
    ),
    (
        M::ReplEnteringReadIgnoresCopy,
        &["614.12", "707.5"],
        &[
            "a-real-artifact-that-enters-as-a-copy-of-a-creature-enters-tapped",
            "a-real-creature-that-enters-as-a-copy-of-a-noncreature-enters-untapped",
        ],
    ),
    (
        M::ReplEnteringReadDropsExceptions,
        &["614.12", "707.9b"],
        &[
            "a-real-artifact-that-enters-as-a-copy-of-a-made-creature-enters-tapped",
            "a-real-artifact-that-enters-as-a-copy-of-a-copy-of-a-made-creature-enters-tapped",
            "a-copy-of-a-token-with-an-added-creature-type-reveals-a-card-of-that-type",
        ],
    ),
    (
        M::ReplDamagePairUnfilled,
        &["614.1a"],
        &["a-real-creature-exiles-what-it-damaged-this-turn-that-would-die"],
    ),
    (
        M::ReplUntappedIgnored,
        &["614.1c"],
        &["a-real-creature-makes-your-lands-enter-untapped"],
    ),
    (
        M::ReplTurnGateIgnored,
        &["615.1"],
        &["a-real-prevention-of-damage-to-you-and-to-this-stops-on-another-players-turn"],
    ),
    (
        M::DiesRiderSparesTokens,
        &["614.1a"],
        &["a-real-creature-exiles-every-dying-opponents-creature-and-makes-a-token-for-each"],
    ),
    (
        M::ReplReflexInEvent,
        &["614.1a"],
        &[
            "exiled-instead-when-you-do-makes-each-token-from-its-own-ordered-trigger",
            "a-real-creature-exiles-every-dying-opponents-creature-and-makes-a-token-for-each",
        ],
    ),
    (
        M::ReplProgramFilterIgnored,
        &["614.1c"],
        &["a-real-creature-makes-your-lands-enter-untapped"],
    ),
    (
        M::ReplCondGateIgnored,
        &["615.1"],
        &[
            "a-real-pilot-prevents-damage-only-while-an-artifact-creature-you-control-attacks",
            "a-real-equipment-prevents-damage-only-while-its-controller-has-a-full-party",
            "a-real-enchantment-prevents-damage-only-while-you-have-a-permanent-of-each-color",
        ],
    ),
    (
        M::ReplCondGateIgnored,
        &["614.10", "611.3a"],
        &[
            "a-real-hellbent-skip-upkeep-skips-only-with-an-empty-hand",
            "a-real-hound-stops-its-opponents-creatures-turning-up-in-its-controllers-turn",
        ],
    ),
    (
        M::ReplRecipientsSplit,
        &["614.5"],
        &[
            "added-damage-applies-once-across-a-redirect",
            "halved-damage-applies-once-across-a-redirect",
        ],
    ),
    (
        M::AllButPrevented,
        &["615.1"],
        &["a-real-prevention-of-all-but-one-damage-leaves-one"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ReplProgramFilterIgnored,
        "gx-core::replace::program_filter",
    ),
    (
        M::ReplAnotherForgotten,
        "gx-compile::routine::m1p_dmgrepl_any",
    ),
    (M::DamageEditKindDropped, "gx-compile::routine::m1p_dmgrepl_any"),
    (M::PreventHalfRoundedDown, "gx-core::replace::values"),
    (M::AllButPrevented, "gx-core::replace::values"),
    (
        M::ReplEnteringReadFromZone,
        "gx-core::replace::program_filter",
    ),
    (M::ReplEnteringReadPrinted, "gx-core::act::entering::grant"),
    (M::ReplEnteringReadIgnoresCopy, "gx-core::act::entering::copying"),
    (M::ReplEnteringReadDropsExceptions, "gx-core::act::entering::grant"),
    (M::ReplDamagePairUnfilled, "gx-core::replace::program_filter"),
    (M::ReplUntappedIgnored, "gx-core::replace::zone_redirect"),
    (M::ReplTurnGateIgnored, "gx-core::replace::program_filter"),
    (M::DiesRiderSparesTokens, "gx-compile::replace"),
    (M::ReplCondGateIgnored, "gx-core::replace::program_filter"),
    (M::ReplReflexInEvent, "gx-core::replace::rider"),
    (M::MadeRowForgetsItsPlayer, "gx-core::replace::program_filter"),
    (M::SourceRowForgetsItsHost, "gx-core::replace::program_filter"),
    (
        M::ReplRecipientsSplit,
        "gx-compile::routine::m1p_dmgrepl_any",
    ),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ReplAnotherForgotten => Some("repl-another-forgotten"),
        M::DamageEditKindDropped => Some("damage-edit-kind-dropped"),
        M::DiesRiderSparesTokens => Some("dies-rider-spares-tokens"),
        M::ReplRecipientsSplit => Some("repl-recipients-split"),
        _ => None,
    }
}
