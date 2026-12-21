// group: Cr702KeywordPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_keyword_points`: engine points
//! for the evergreen keyword rules of CR 702.1 to 702.20 that only a
//! store-rewriting or card-rewriting wrong engine used to prove (#6230). Each
//! variant turns on one `gx_state::mutant` point, a wrong branch where the
//! keyword is read: the block checks of `gx-core::control::combat::block`,
//! the damage steps and trample of `gx-core::control::combat`, the attack
//! taps and candidates, the `{T}` cost check of `gx-core::control::activate`,
//! the flash timing of `gx-core::control::cast`, the target checks of
//! `gx-core::target`, the damage results of `gx-core::act`, the protection
//! byte and filter candidate of `gx-view::chars` and the checks of
//! `gx-view::sba_cand`. A variant that replaces a fixture of the same
//! mistake keeps its name and rows. Compiled in a debug build only.

group! {
    Cr702KeywordPoints;
    /// A filter's keyword test reads only the printed keywords: a creature
    /// that only has the keyword granted does not match (CR 702.1d).
    KeywordFilterPrintedOnly,
    /// Any damage marks the deathtouch flag, the source unread (CR 702.2b).
    DeathtouchSourceNotChecked,
    /// Deathtouch counts only while its source is on the battlefield: damage
    /// from a source in another zone destroys nothing (CR 702.2d).
    DeathtouchNeedsABattlefieldSource,
    /// A source that has left the battlefield deals its damage with no
    /// keywords: its last known information is not read (CR 702.2e,
    /// 702.15c).
    LkiKeywordsDropped,
    /// Every creature deals combat damage in the first-strike step, so a
    /// first striker's victim strikes back (CR 702.7b, 702.4b).
    FirstStrikeVictimStrikesBack,
    /// A creature that lost double strike after the first combat damage step
    /// deals damage again in the regular step (CR 702.4c).
    LostDoubleStrikeStillDeals,
    /// A first striker that gains double strike after the first step deals
    /// no damage in the regular step (CR 702.4d).
    FirstStrikeShadowsDoubleStrike,
    /// A creature that gains first strike after the first step deals no
    /// damage in the regular step (CR 702.7c).
    FirstStrikeGainedLateDealsNothing,
    /// A card with flash is listed as castable only in a main phase, not in
    /// the combat of another seat's turn (CR 702.8a).
    FlashListedOnlyInMainPhases,
    /// A creature with flying may block only a creature with flying
    /// (CR 702.9b).
    FlierBlocksOnlyFliers,
    /// A creature with reach and no flying may not block a flier (CR 702.17b).
    ReachNeedsFlyingToBlockFlier,
    /// An intimidate creature is blocked only by creatures that share a
    /// colour with it, no artifact creature (CR 702.13b).
    IntimidateBlockedByColourOnly,
    /// Intimidate is read as fear: only artifact and black creatures may
    /// block (CR 702.13b).
    IntimidateReadAsFear,
    /// A landwalker can't be blocked even when the defending player controls
    /// no land of its type (CR 702.14c).
    LandwalkAlways,
    /// A blocker with landwalk cancels the attacker's landwalk (CR 702.14d).
    LandwalkersCancel,
    /// A tapped creature with haste is offered as an attacker (CR 702.10b).
    HasteAttackerMayBeTapped,
    /// A tapped creature with haste is offered its `{T}` ability (CR 702.10c).
    HasteTapCostPaidWhileTapped,
    /// A summoning-sick creature that a control effect gave its controller
    /// reads no haste for attacking: a creature taken with haste may not
    /// attack (CR 302.6, 702.10b, 613.1b). No ledger row: only the
    /// `haste-grant` template's cases kill it (`template::SPECS`).
    TakenHasteUnread,
    /// A creature with hexproof can't be the target of its own controller's
    /// spells either (CR 702.11b).
    HexproofBlocksItsController,
    /// "Hexproof from A and from B" keeps only its first quality, colours
    /// before types (CR 702.11f).
    HexproofFromFirstQualityOnly,
    /// "Hexproof from each colour" keeps only its last colour (CR 702.11g).
    HexproofFromLastColourOnly,
    /// An indestructible creature is destroyed once its marked damage
    /// reaches twice its toughness (CR 702.12b).
    IndestructibleDiesToOverkill,
    /// The life a lifelink source gains for damage to a creature is capped
    /// at that creature's toughness (CR 702.15b).
    LifelinkGainCappedByToughness,
    /// Lifelink counts only while its source is on the battlefield: damage
    /// from another zone gains no life (CR 702.15d).
    LifelinkNeedsABattlefieldSource,
    /// An Equipment stays on a permanent with protection from one of its
    /// colours (CR 702.16d).
    ProtectionLetsEquipmentStay,
    /// A protection from two colours keeps only the first (CR 702.16g).
    ProtectionFirstQualityOnly,
    /// A protection from each colour keeps only the last colour (CR 702.16i).
    ProtectionLastColourOnly,
    /// Protection from everything stops no block: only the colour
    /// protections do (CR 702.16j).
    EverythingProtectionLetsBlocks,
    /// Shroud is read as hexproof: its controller may still target it
    /// (CR 702.18a).
    ShroudReadAsHexproof,
    /// Trample over planeswalkers is read as plain trample (CR 702.19c,
    /// 702.19e).
    TrampleOverPwIsPlain,
    /// Plain trample is read as trample over planeswalkers (CR 702.19f).
    PlainTrampleOverflows,
    /// Only the first attacker with vigilance stays untapped; the ones
    /// declared after it tap (CR 702.20b).
    VigilanceSparesOnlyTheFirstAttacker,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::KeywordFilterPrintedOnly, "keyword-filter-printed-only"),
    (M::DeathtouchSourceNotChecked, "deathtouch-source-not-checked"),
    (M::DeathtouchNeedsABattlefieldSource, "deathtouch-needs-battlefield-source"),
    (M::LkiKeywordsDropped, "lki-keywords-dropped"),
    (M::FirstStrikeVictimStrikesBack, "first-strike-victim-strikes-back"),
    (M::LostDoubleStrikeStillDeals, "lost-double-strike-still-deals"),
    (M::FirstStrikeShadowsDoubleStrike, "first-strike-shadows-double-strike"),
    (M::FirstStrikeGainedLateDealsNothing, "late-first-strike-deals-nothing"),
    (M::FlashListedOnlyInMainPhases, "flash-main-phases-only"),
    (M::FlierBlocksOnlyFliers, "flier-blocks-only-fliers"),
    (M::ReachNeedsFlyingToBlockFlier, "reach-needs-flying"),
    (M::IntimidateBlockedByColourOnly, "intimidate-colour-only"),
    (M::IntimidateReadAsFear, "intimidate-read-as-fear"),
    (M::LandwalkAlways, "landwalk-always-unblockable"),
    (M::LandwalkersCancel, "landwalkers-cancel"),
    (M::HasteAttackerMayBeTapped, "haste-attacker-may-be-tapped"),
    (M::HasteTapCostPaidWhileTapped, "haste-taps-while-tapped"),
    (M::TakenHasteUnread, "taken-haste-unread"),
    (M::HexproofBlocksItsController, "hexproof-bars-its-controller"),
    (M::HexproofFromFirstQualityOnly, "hexproof-from-first-quality-only"),
    (M::HexproofFromLastColourOnly, "hexproof-from-last-colour-only"),
    (M::IndestructibleDiesToOverkill, "indestructible-dies-to-overkill"),
    (M::LifelinkGainCappedByToughness, "lifelink-gain-capped-by-toughness"),
    (M::LifelinkNeedsABattlefieldSource, "lifelink-needs-battlefield-source"),
    (M::ProtectionLetsEquipmentStay, "protection-lets-equipment-stay"),
    (M::ProtectionFirstQualityOnly, "protection-first-colour-only"),
    (M::ProtectionLastColourOnly, "protection-last-colour-only"),
    (M::EverythingProtectionLetsBlocks, "everything-protection-lets-blocks"),
    (M::ShroudReadAsHexproof, "shroud-read-as-hexproof"),
    (M::TrampleOverPwIsPlain, "trample-over-pw-is-plain"),
    (M::PlainTrampleOverflows, "plain-trample-overflows"),
    (M::VigilanceSparesOnlyTheFirstAttacker, "vigilance-spares-only-the-first"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::LkiKeywordsDropped, &["702.15c", "702.2e"]),
    (M::LostDoubleStrikeStillDeals, &["702.4c"]),
    (M::FirstStrikeShadowsDoubleStrike, &["702.4d"]),
    (M::FirstStrikeGainedLateDealsNothing, &["702.7c"]),
    (M::LandwalkAlways, &["702.14c"]),
    (M::LandwalkersCancel, &["702.14d"]),
    (M::ProtectionLetsEquipmentStay, &["702.16d"]),
    (M::EverythingProtectionLetsBlocks, &["702.16j"]),
    (M::TrampleOverPwIsPlain, &["702.19c", "702.19e"]),
    (M::PlainTrampleOverflows, &["702.19f"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::KeywordFilterPrintedOnly,
        &["702.1d"],
        &["a-real-flying-damage-sweep-hits-a-printed-and-a-granted-flier"],
    ),
    (
        M::DeathtouchSourceNotChecked,
        &["702.2b"],
        &["a-real-creature-damaged-beside-a-deathtouch-creature-survives"],
    ),
    (
        M::DeathtouchNeedsABattlefieldSource,
        &["702.2d"],
        &["a-real-deathtouch-source-in-a-graveyard-destroys-the-creature-it-damages"],
    ),
    (
        M::FirstStrikeVictimStrikesBack,
        &["702.7b", "702.4b"],
        &[
            "a-real-first-strike-attacker-kills-its-blocker-unharmed",
            "a-real-double-strike-attacker-kills-its-blocker-unharmed",
        ],
    ),
    (
        M::FlashListedOnlyInMainPhases,
        &["702.8a"],
        &["a-real-flash-creature-casts-in-an-opponents-combat"],
    ),
    (
        M::FlierBlocksOnlyFliers,
        &["702.9b"],
        &["a-real-flier-may-block-a-creature-without-flying"],
    ),
    (
        M::ReachNeedsFlyingToBlockFlier,
        &["702.17b"],
        &["a-real-reach-creature-blocks-a-flier"],
    ),
    (
        M::IntimidateBlockedByColourOnly,
        &["702.13b"],
        &["a-real-intimidate-creature-is-blocked-by-an-artifact-creature"],
    ),
    (
        M::IntimidateReadAsFear,
        &["702.13"],
        &["intimidate-twice-needs-a-shared-colour"],
    ),
    (
        M::HasteAttackerMayBeTapped,
        &["702.10b"],
        &["a-real-haste-creature-that-is-tapped-cannot-attack"],
    ),
    (
        M::HasteTapCostPaidWhileTapped,
        &["702.10c"],
        &["a-real-haste-creature-that-is-tapped-cannot-pay-tap"],
    ),
    (
        M::HexproofBlocksItsController,
        &["702.11b"],
        &["a-real-hexproof-creature-is-targeted-by-its-controller"],
    ),
    (
        M::HexproofFromFirstQualityOnly,
        &["702.11f"],
        &["a-real-hexproof-from-two-qualities-blocks-each-of-them"],
    ),
    (
        M::HexproofFromLastColourOnly,
        &["702.11g"],
        &["a-real-hexproof-from-each-colour-blocks-a-spell-of-any-colour"],
    ),
    (
        M::IndestructibleDiesToOverkill,
        &["702.12b"],
        &["a-real-indestructible-creature-survives-damage-far-above-its-toughness"],
    ),
    (
        M::LifelinkGainCappedByToughness,
        &["702.15b"],
        &["a-real-lifelink-attacker-gains-all-the-damage-it-deals-to-a-smaller-blocker"],
    ),
    (
        M::LifelinkNeedsABattlefieldSource,
        &["702.15d"],
        &["a-real-lifelink-source-in-a-graveyard-still-gains-life"],
    ),
    (
        M::ProtectionFirstQualityOnly,
        &["702.16g"],
        &["protection-from-two-colours-twice"],
    ),
    (
        M::ProtectionLastColourOnly,
        &["702.16i"],
        &["protection-from-each-colour"],
    ),
    (
        M::ShroudReadAsHexproof,
        &["702.18"],
        &["shroud-twice-is-not-targeted-by-anyone"],
    ),
    (
        M::ShroudReadAsHexproof,
        &["702.18a"],
        &["a-real-shroud-creature-cannot-be-targeted-by-its-controller"],
    ),
    (
        M::VigilanceSparesOnlyTheFirstAttacker,
        &["702.20b"],
        &["a-real-vigilance-creatures-attacking-together-stay-untapped"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::KeywordFilterPrintedOnly, "gx-view::chars"),
    (M::DeathtouchSourceNotChecked, "gx-core::act"),
    (M::DeathtouchNeedsABattlefieldSource, "gx-core::act"),
    (M::LkiKeywordsDropped, "gx-core::act"),
    (M::FirstStrikeVictimStrikesBack, "gx-core::control::combat"),
    (M::LostDoubleStrikeStillDeals, "gx-core::control::combat"),
    (M::FirstStrikeShadowsDoubleStrike, "gx-core::control::combat"),
    (M::FirstStrikeGainedLateDealsNothing, "gx-core::control::combat"),
    (M::FlashListedOnlyInMainPhases, "gx-core::control::cast"),
    (M::FlierBlocksOnlyFliers, "gx-core::control::combat"),
    (M::ReachNeedsFlyingToBlockFlier, "gx-core::control::combat"),
    (M::IntimidateBlockedByColourOnly, "gx-core::control::combat"),
    (M::IntimidateReadAsFear, "gx-core::control::combat"),
    (M::LandwalkAlways, "gx-core::control::combat"),
    (M::LandwalkersCancel, "gx-core::control::combat"),
    (M::HasteAttackerMayBeTapped, "gx-core::control::combat"),
    (M::HasteTapCostPaidWhileTapped, "gx-core::control::activate"),
    (M::TakenHasteUnread, "gx-core::control::combat"),
    (M::HexproofBlocksItsController, "gx-core::target"),
    (M::HexproofFromFirstQualityOnly, "gx-core::target"),
    (M::HexproofFromLastColourOnly, "gx-core::target"),
    (M::IndestructibleDiesToOverkill, "gx-view::sba_cand"),
    (M::LifelinkGainCappedByToughness, "gx-core::act"),
    (M::LifelinkNeedsABattlefieldSource, "gx-core::act"),
    (M::ProtectionLetsEquipmentStay, "gx-view::sba_cand"),
    (M::ProtectionFirstQualityOnly, "gx-view::chars"),
    (M::ProtectionLastColourOnly, "gx-view::chars"),
    (M::EverythingProtectionLetsBlocks, "gx-core::control::combat"),
    (M::ShroudReadAsHexproof, "gx-core::target"),
    (M::TrampleOverPwIsPlain, "gx-core::control::combat"),
    (M::PlainTrampleOverflows, "gx-core::control::combat"),
    (M::VigilanceSparesOnlyTheFirstAttacker, "gx-core::control::combat"),
];
