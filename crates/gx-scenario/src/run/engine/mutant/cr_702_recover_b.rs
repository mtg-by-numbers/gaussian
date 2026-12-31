// group: Cr702RecoverB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_recover_b`: a wrong engine of its
//! own for ids whose only proof was a copy of another mistake or was credited
//! to a neighbour (#4806). Each variant turns on a cold `gx_state::mutant::on`
//! point in `gx-core` that breaks the one thing the id says and nothing else
//! the scenario cites. All of them break the engine, none edits a scenario's
//! own card. Compiled in a debug build only.

group! {
    Cr702RecoverB;
    /// The held information of a departed wither source is not read, so its
    /// damage is marked (CR 702.80b).
    WitherHeldInfoUnread,
    /// A wither source in exile loses wither (CR 702.80c).
    WitherLostInExile,
    /// Damage from a wither source is marked as well as dealt as counters
    /// (CR 702.80).
    WitherAlsoMarksDamage,
    /// The held information of a departed infect source is not read, so its
    /// damage is life loss (CR 702.90d).
    InfectHeldInfoUnread,
    /// An infect source in exile loses infect (CR 702.90e).
    InfectLostInExile,
    /// An infect source puts one counter, whatever the damage (CR 702.90).
    InfectOneCounter,
    /// Infect damage to a player also makes that player lose that much life
    /// (CR 702.90b).
    InfectPlayerAlsoLosesLife,
    /// Fear is read as "artifact creatures only": a black creature that is no
    /// artifact may not block (CR 702.36).
    FearArtifactOnly,
    /// A card with flash keeps its quick timing only while the stack is empty
    /// (CR 702.8).
    FlashNeedsEmptyStack,
    /// A trampler whose blockers are all gone assigns nothing to the player
    /// (CR 702.19d).
    TrampleNoBlockerAssignsNone,
    /// A trampler's blocker counts only the damage marked on it toward lethal,
    /// not what other attackers assign it in the same step (CR 702.19b).
    TrampleLethalMarkedOnly,
    /// A trampler's damage is asked before a later attacker's choice for a
    /// blocker they share, so that choice counts 0 toward its lethal
    /// (CR 702.19b).
    TrampleLethalLaterChoiceZero,
    /// Protection stops a spell with the quality from targeting but not an
    /// ability from a source with it (CR 702.16b).
    ProtectionSpellsOnly,
    /// An Aura with the quality stays attached to the permanent with
    /// protection (CR 702.16c).
    ProtectionLetsAurasStay,
    /// Damage dealt by a source that itself has protection is prevented
    /// (CR 702.16e).
    ProtectionPreventsItsOwnDamage,
    /// Protection from a quality that is no colour does not stop a block
    /// (CR 702.16f).
    ProtectionBlockColourOnly,
    /// A creature with menace cannot block at all (CR 702.111a).
    MenaceCannotBlock,
    /// A creature with menace may block only beside another potential blocker
    /// (CR 702.111).
    MenaceBlockerNeedsPartner,
    /// A lone blocker of a menace attacker owes no second blocker, so the
    /// declaration may end with one (CR 702.111b).
    MenaceSecondBlockerNotOwed,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::WitherHeldInfoUnread, "wither-lki-ignored"),
    (M::WitherLostInExile, "wither-lost-in-exile"),
    (M::WitherAlsoMarksDamage, "wither-also-marks-damage"),
    (M::InfectHeldInfoUnread, "infect-lki-ignored"),
    (M::InfectLostInExile, "infect-lost-in-exile"),
    (M::InfectOneCounter, "infect-one-counter"),
    (M::InfectPlayerAlsoLosesLife, "infect-player-also-loses-life"),
    (M::FearArtifactOnly, "fear-artifact-only"),
    (M::FlashNeedsEmptyStack, "flash-needs-empty-stack"),
    (M::TrampleNoBlockerAssignsNone, "trample-no-blocker-assigns-none"),
    (M::TrampleLethalMarkedOnly, "trample-lethal-marked-only"),
    (M::TrampleLethalLaterChoiceZero, "trample-lethal-later-choice-zero"),
    (M::ProtectionSpellsOnly, "protection-spells-only"),
    (M::ProtectionLetsAurasStay, "protection-lets-auras-stay"),
    (M::ProtectionPreventsItsOwnDamage, "protection-prevents-its-own-damage"),
    (M::ProtectionBlockColourOnly, "protection-block-colour-only"),
    (M::MenaceCannotBlock, "menace-cannot-block"),
    (M::MenaceBlockerNeedsPartner, "menace-blocker-needs-partner"),
    (M::MenaceSecondBlockerNotOwed, "menace-second-blocker-not-owed"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::WitherHeldInfoUnread,
        &["702.80b"],
        &["a-sacrificed-wither-source-deals-counters"],
    ),
    (
        M::WitherLostInExile,
        &["702.80c"],
        &["a-wither-source-in-exile-deals-counters"],
    ),
    (
        M::WitherAlsoMarksDamage,
        &["702.80"],
        &["wither-twice-deals-minus-counters"],
    ),
    (
        M::WitherAlsoMarksDamage,
        &["702.80a"],
        &["a-real-wither-creature-leaves-the-survivor-counters-and-no-damage"],
    ),
    (
        M::InfectHeldInfoUnread,
        &["702.90d"],
        &["a-sacrificed-infect-source-gives-poison"],
    ),
    (
        M::InfectLostInExile,
        &["702.90e"],
        &["an-infect-source-in-exile-gives-poison"],
    ),
    (
        M::InfectOneCounter,
        &["702.90"],
        &["infect-twice-deals-minus-counters"],
    ),
    (
        M::InfectOneCounter,
        &["702.90c"],
        &["a-real-infect-creature-puts-counters-on-a-blocker-and-marks-no-damage"],
    ),
    (
        M::FearArtifactOnly,
        &["702.36"],
        &["fear-twice-blocked-by-black-or-artifact"],
    ),
    (
        M::FearArtifactOnly,
        &["702.36b"],
        &["a-real-fear-creature-is-blocked-by-a-black-creature"],
    ),
    (
        M::FlashNeedsEmptyStack,
        &["702.8"],
        &["a-flash-creature-is-cast-in-response-to-a-spell"],
    ),
    (
        M::TrampleNoBlockerAssignsNone,
        &["702.19d"],
        &["trample-with-no-blocker-left-assigns-all-to-the-player"],
    ),
    (
        M::TrampleLethalMarkedOnly,
        &["702.19b"],
        &[
            "a-trampler-counts-an-earlier-attackers-damage-to-their-shared-blocker",
            "a-trampler-counts-a-later-attackers-damage-to-their-shared-blocker",
        ],
    ),
    (
        M::TrampleLethalLaterChoiceZero,
        &["702.19b"],
        &["a-trampler-counts-a-later-attackers-chosen-damage-to-their-shared-blocker"],
    ),
    (
        M::ProtectionSpellsOnly,
        &["702.16b"],
        &["a-dead-sources-trigger-respects-hexproof-from-and-protection"],
    ),
    (
        M::ProtectionLetsAurasStay,
        &["702.16c"],
        &[
            "protection-from-a-colour",
            "a-real-mill-put-offers-no-aura-when-the-only-creature-has-protection-from-it",
        ],
    ),
    (
        M::ProtectionPreventsItsOwnDamage,
        &["702.16e"],
        &["protection-prevents-damage"],
    ),
    (
        M::ProtectionBlockColourOnly,
        &["702.16f"],
        &["protection-from-a-creature-type"],
    ),
    (
        M::MenaceCannotBlock,
        &["702.111a"],
        &[
            "a-creature-with-menace-may-block-alone",
            "a-creature-with-menace-may-block-beside-another",
        ],
    ),
    (
        M::MenaceBlockerNeedsPartner,
        &["702.111"],
        &["a-creature-with-menace-may-block-alone"],
    ),
    (
        M::InfectPlayerAlsoLosesLife,
        &["702.90b"],
        &["a-real-infect-creature-gives-a-player-poison-and-no-life-loss"],
    ),
    (
        M::MenaceSecondBlockerNotOwed,
        &["702.111b"],
        &["a-real-menace-attacker-is-owed-its-second-blocker"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::WitherHeldInfoUnread, "gx-core::act"),
    (M::WitherLostInExile, "gx-core::act"),
    (M::WitherAlsoMarksDamage, "gx-core::act"),
    (M::InfectHeldInfoUnread, "gx-core::act"),
    (M::InfectLostInExile, "gx-core::act"),
    (M::InfectOneCounter, "gx-core::act"),
    (M::InfectPlayerAlsoLosesLife, "gx-core::act"),
    (M::FearArtifactOnly, "gx-core::control::combat"),
    (M::FlashNeedsEmptyStack, "gx-core::control::cast"),
    (M::TrampleNoBlockerAssignsNone, "gx-core::control::combat"),
    (M::TrampleLethalMarkedOnly, "gx-core::control::combat"),
    (M::TrampleLethalLaterChoiceZero, "gx-core::control::combat"),
    (M::ProtectionSpellsOnly, "gx-core::target"),
    (M::ProtectionLetsAurasStay, "gx-view::sba_cand"),
    // The row of 702.16c names the check that acts on what this one finds.
    (M::ProtectionLetsAurasStay, "gx-core::control::sba"),
    (M::ProtectionPreventsItsOwnDamage, "gx-core::replace"),
    (M::ProtectionBlockColourOnly, "gx-core::control::combat"),
    (M::MenaceCannotBlock, "gx-core::control::combat"),
    (M::MenaceBlockerNeedsPartner, "gx-core::control::combat"),
    (M::MenaceSecondBlockerNotOwed, "gx-core::control::combat"),
];
