// group: Cr701ActionPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_701_action_points`: engine points
//! for the keyword actions of CR 701 that only a store-rewriting or
//! card-rewriting wrong engine used to prove (#6230). Each variant turns on
//! one `gx_state::mutant` point, a wrong branch where the action is carried
//! out: the counter, exile, sacrifice and mill ops of `gx-core::exec`; scry
//! and surveil of 0 in `gx-core::exec::library`; the reveal op and the
//! reveal and shuffle folds of `gx-state::event`; the transform and convert
//! test of `gx-core::exec::faces`, the put-transformed check of
//! `gx-core::exec::library`, a "can't" replacement's test in
//! `gx-core::replace`, the face-change fold of `gx-state::event` and the
//! "transforms" trigger bucket of `gx-view::trig_index`; and the exert lock
//! of the untap step. A second batch adds goad's tally in
//! `gx-core::control::combat` and its duration in `gx-view::ce`; the
//! monstrous fact across a zone change in `gx-state::event`; suspect and
//! the Ring-bearer in `gx-core::exec` (the records `ADD_EFFECT` makes, the
//! unsuspect and the tempt), the suspect's rule part in `gx-view::chars` and
//! the Ring-bearer condition in `gx-core::control::combat`; the manifest,
//! cloak and manifest dread op and the face-up turn of `gx-core::exec`; and
//! the attach and unattach op. A variant that replaces a fixture of the same
//! mistake keeps its name and rows. Compiled in a debug build only.

group! {
    Cr701ActionPoints;
    /// A countered spell goes to exile, not its owner's graveyard (CR 701.6a).
    CounteredToExile,
    /// A countered spell goes to its controller's graveyard, not its owner's
    /// (CR 701.6b).
    CounterToControllersYard,
    /// An object exiled from a hand or a graveyard stays there (CR 701.13a).
    ExileOnlyFromPlay,
    /// A permanent exiled from the battlefield goes to its owner's
    /// graveyard instead (CR 701.13a).
    ExileToYard,
    /// An indestructible permanent is not sacrificed: a sacrifice leaves it
    /// on the battlefield (CR 701.8c).
    IndestructibleStopsSacrifice,
    /// A mill puts only the first card into the graveyard (CR 701.17a).
    MillOneCard,
    /// A mill that would empty the library mills nothing (CR 701.17b).
    MillShortDoesNothing,
    /// A mill that would empty the library stops one card short: the last
    /// card stays in the library (CR 701.17d).
    MillShortStops,
    /// A milled card goes to exile, where nothing looking in the graveyard
    /// finds it (CR 701.17c).
    MilledCardLost,
    /// `SCRY` with count 0 looks at 1 card instead of doing nothing
    /// (CR 701.22b).
    ScryZeroLooks,
    /// `SURVEIL` with count 0 looks at 1 card instead of doing nothing
    /// (CR 701.25c).
    SurveilZeroLooks,
    /// Who knew the cards of a scry or surveil still knows each of them once two or more were put
    /// back in an order out of sight (CR 401.2).
    ScryOrderSeen,
    /// Who knew a card sees where it stands between two answers of a scry (wrong, CR 401.2).
    ScryOrderSeenMidway,
    /// A library played with its top card revealed shows the new top card between two answers of a scry (wrong, CR
    /// 401.2, 701.22a).
    ScryTopChangesMidway,
    /// A reveal pulls the card out of its zone (CR 701.20b).
    RevealMovesCard,
    /// Revealing a revealed card hides it again (CR 701.20c).
    RevealTwiceHides,
    /// A shuffle leaves the revealed cards revealed, and the same objects
    /// (CR 701.20d).
    ShuffleKeepsReveal,
    /// A transform does nothing (CR 701.27a, 701.27c, 712.15).
    TransformNoop,
    /// A convert does nothing (CR 701.28a, 701.28c).
    ConvertNoop,
    /// A transform never turns a permanent back to its front face
    /// (CR 701.27a).
    TransformOneWay,
    /// A transformed permanent is a new object (CR 701.27c).
    TransformNewObject,
    /// A card that is not double-faced has a back face to turn to (CR 701.27d,
    /// 701.28d, 712.7).
    PlainCardsTurn,
    /// An instant or sorcery face may be turned to (CR 701.27e, 701.28e).
    SpellFacesTurn,
    /// An ability of a permanent that already transformed since the ability
    /// was put onto the stack transforms it again as it resolves (CR 701.27g,
    /// 701.28f).
    StaleTransformRuns,
    /// A card whose back face is an instant or sorcery, put onto the
    /// battlefield transformed or converted from the stack, is not put into
    /// its owner's graveyard: the move is tried with that face up, and the
    /// card stays where it was (CR 701.27j, 701.28h).
    SpellBackFaceEnters,
    /// A permanent that can't transform still converts (CR 701.28g).
    ConvertIgnoresCantTransform,
    /// The "transforms" trigger listens for a permanent becoming tapped, so
    /// a transform or convert never triggers it (CR 701.27f).
    TransformsReadAsTapped,
    /// An exerted creature untaps during its controller's next untap step
    /// anyway (CR 701.43, 701.43a).
    ExertUntapsAnyway,
    /// The monstrous designation survives a zone change: a permanent that
    /// leaves the battlefield and comes back is still monstrous (CR 701.37b).
    MonstrousSurvivesLeaving,
    /// Only the first goader's goad counts, so a creature goaded by two
    /// players may attack the second (CR 701.15c).
    OneGoaderCounts,
    /// A second goad by the same player adds another combat requirement
    /// instead of having no effect (CR 701.15d).
    RepeatGoadAddsRequirement,
    /// An effect that lasts until its controller's next turn never ends, so a
    /// goad outlasts its goader's next turn (CR 701.15a).
    GoadNeverEnds,
    /// Suspecting wears off at cleanup instead of lasting until the permanent
    /// leaves or is unsuspected (CR 701.60, 701.60a).
    SuspectEndsAtEot,
    /// Unsuspecting a suspected permanent does nothing (CR 701.60a).
    UnsuspectIgnored,
    /// A suspected permanent can still block (CR 701.60c).
    SuspectCanBlock,
    /// Suspecting an already-suspected permanent suspects it again, with a
    /// fresh timestamp (CR 701.60d).
    RepeatSuspectReapplies,
    /// Choosing a new Ring-bearer keeps the old Ring-bearer designated too
    /// (CR 701.54, 701.54a).
    RingKeepsOldBearer,
    /// The Ring's tempt count stays stuck at 1, never unlocking levels 2-4
    /// (CR 701.54c).
    RingStuckAtOne,
    /// The Ring tempts a seat with no Ring-bearer silently: "whenever the
    /// Ring tempts you" does not trigger (CR 701.54d).
    RingTemptNeedsCreature,
    /// An "if this creature is your Ring-bearer" condition is ignored
    /// (CR 701.54e).
    RingBearerCondIgnored,
    /// No creature is found to be a player's Ring-bearer when an ability reads it
    /// (CR 701.54e).
    RingBearerOfNobody,
    /// A Ring-bearer that is no creature counts as the creature chosen just now, when none was
    /// (CR 701.54a).
    RingChosenAnyBearer,
    /// A manifested, cloaked or dread-manifested card enters face up
    /// (CR 701.40a, 708.2a).
    ManifestFaceUp,
    /// Manifest dread does not put the unchosen card into its owner's
    /// graveyard (CR 701.62, 701.62a).
    DreadNoGraveyard,
    /// The card chosen for manifest dread stays in the library when it can't be
    /// manifested (CR 701.62a, 701.40f).
    DreadRefusedCardStays,
    /// Manifest dread with an empty library is no manifest dread: nothing
    /// that listens for one triggers (CR 701.62b).
    DreadEmptySilent,
    /// No trigger hears that a player manifested dread (CR 701.62b).
    DreadTriggerSilent,
    /// The event of a manifested dread does not say which card it put into the graveyard (CR 701.62a, 603.2).
    DreadNamesNoCard,
    /// A saddled permanent that is saddled again becomes saddled anew (CR 702.171b).
    SaddledAgainIsHeard,
    /// A face-down instant or sorcery card turns face up instead of being
    /// revealed and left face down (CR 701.40g, 701.58g).
    SpellTurnsFaceUp,
    /// Attaching a permanent to a host does not move it: an attach that can
    /// happen does nothing (CR 701.3, 701.3a).
    AttachReverted,
    /// Attaching an object to the host it is attached to attaches it again
    /// (CR 701.3c).
    EquipReattaches,
    /// An unattach does nothing: the object stays attached (CR 701.3d).
    UnattachIgnored,
    /// A countered spell goes to its owner's graveyard though the effect says
    /// another zone (CR 614.6).
    CounteredAlwaysToYard,
    /// A card an effect puts onto the battlefield face down is a plain 2/2, whatever that effect
    /// lists for it (wrong, CR 708.2).
    FaceDownPutIsPlain,
    /// The subtype that an effect lists for a face-down card is dropped (wrong, CR 708.2).
    FaceDownSubtypeDropped,
    /// A creature card that is no manifested or cloaked one turns up for its mana cost (wrong, CR 708.7).
    FaceDownPutTurnsUpForMana,
    /// A `SET_FACE` probe only checks that the permanent is on the battlefield, ignoring transform/convert rules
    /// and "can't transform" effects (wrong, CR 608.2c, 701.27g, 701.28f, 701.28g).
    FaceCanIgnoresRules,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CounteredAlwaysToYard, "countered-spell-always-to-graveyard"),
    (M::CounteredToExile, "countered-to-exile"),
    (M::CounterToControllersYard, "counter-to-controllers-yard"),
    (M::ExileOnlyFromPlay, "exile-only-from-play"),
    (M::ExileToYard, "exile-to-yard"),
    (M::IndestructibleStopsSacrifice, "indestructible-stops-sacrifice"),
    (M::MillOneCard, "mill-one-card"),
    (M::MillShortDoesNothing, "mill-short-does-nothing"),
    (M::MillShortStops, "mill-short-stops"),
    (M::MilledCardLost, "milled-card-lost"),
    (M::ScryZeroLooks, "scry-zero-looks"),
    (M::SurveilZeroLooks, "surveil-zero-looks"),
    (M::ScryOrderSeen, "scry-order-seen-by-all"),
    (M::ScryOrderSeenMidway, "scry-order-seen-midway"),
    (M::ScryTopChangesMidway, "scry-top-changes-midway"),
    (M::RevealMovesCard, "reveal-moves-card"),
    (M::RevealTwiceHides, "reveal-twice-hides"),
    (M::ShuffleKeepsReveal, "shuffle-keeps-reveal"),
    (M::TransformNoop, "transform-noop"),
    (M::ConvertNoop, "convert-noop"),
    (M::TransformOneWay, "transform-one-way"),
    (M::TransformNewObject, "transform-new-object"),
    (M::PlainCardsTurn, "plain-cards-turn"),
    (M::SpellFacesTurn, "spell-faces-turn"),
    (M::StaleTransformRuns, "stale-transform-runs"),
    (M::SpellBackFaceEnters, "spell-back-face-enters"),
    (M::ConvertIgnoresCantTransform, "convert-ignores-cant-transform"),
    (M::TransformsReadAsTapped, "transforms-read-as-tapped"),
    (M::ExertUntapsAnyway, "exert-untaps-anyway"),
    (M::MonstrousSurvivesLeaving, "monstrous-survives-leaving"),
    (M::OneGoaderCounts, "one-goader-counts"),
    (M::RepeatGoadAddsRequirement, "repeat-goad-adds-requirement"),
    (M::GoadNeverEnds, "next-turn-effect-never-ends"),
    (M::SuspectEndsAtEot, "suspect-ends-at-eot"),
    (M::UnsuspectIgnored, "unsuspect-ignored"),
    (M::SuspectCanBlock, "suspect-can-block"),
    (M::RepeatSuspectReapplies, "repeat-suspect-reapplies"),
    (M::RingKeepsOldBearer, "ring-keeps-old-bearer"),
    (M::RingStuckAtOne, "ring-stuck-at-one"),
    (M::RingTemptNeedsCreature, "ring-tempt-needs-creature"),
    (M::RingBearerCondIgnored, "ring-bearer-cond-ignored"),
    (M::RingBearerOfNobody, "ring-bearer-of-nobody"),
    (M::RingChosenAnyBearer, "ring-chosen-any-bearer"),
    (M::ManifestFaceUp, "manifest-enters-face-up"),
    (M::DreadNoGraveyard, "dread-no-graveyard"),
    (M::DreadRefusedCardStays, "dread-refused-card-stays"),
    (M::DreadEmptySilent, "dread-empty-silent"),
    (M::DreadTriggerSilent, "dread-unheard"),
    (M::DreadNamesNoCard, "dread-names-no-card"),
    (M::SaddledAgainIsHeard, "saddled-again-is-heard"),
    (M::SpellTurnsFaceUp, "spell-turns-face-up"),
    (M::AttachReverted, "attach-does-nothing"),
    (M::EquipReattaches, "reattach-to-same-host"),
    (M::UnattachIgnored, "unattach-ignored"),
    (M::FaceDownPutIsPlain, "face-down-put-is-plain"),
    (M::FaceDownSubtypeDropped, "face-down-subtype-dropped"),
    (M::FaceDownPutTurnsUpForMana, "face-down-put-turns-up-for-mana"),
    (M::FaceCanIgnoresRules, "face-can-ignores-rules"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ExileToYard, &["701.13", "701.13a"]),
    (M::IndestructibleStopsSacrifice, &["701.8c"]),
    (M::MillShortDoesNothing, &["701.17b"]),
    (M::MillShortStops, &["701.17d"]),
    (M::ScryZeroLooks, &["701.22b"]),
    (M::DreadTriggerSilent, &["701.62b"]),
    (M::SurveilZeroLooks, &["701.25c"]),
    (M::RevealMovesCard, &["701.20b"]),
    (M::RevealTwiceHides, &["701.20c"]),
    (M::ShuffleKeepsReveal, &["701.20d"]),
    (M::TransformNoop, &["701.27", "701.27a", "701.27c", "712.15"]),
    (M::ConvertNoop, &["701.28", "701.28a", "701.28c"]),
    (M::PlainCardsTurn, &["712.7"]),
    (M::PlainCardsTurn, &["701.27d", "701.28d", "712.7"]),
    (M::SpellFacesTurn, &["701.27e", "701.28e"]),
    (M::StaleTransformRuns, &["701.27g", "701.28f"]),
    (M::ConvertIgnoresCantTransform, &["701.28g"]),
    (M::TransformsReadAsTapped, &["701.27f"]),
    (M::ExertUntapsAnyway, &["701.43", "701.43a"]),
    (M::MonstrousSurvivesLeaving, &["701.37b"]),
    (M::OneGoaderCounts, &["701.15c"]),
    (M::RepeatGoadAddsRequirement, &["701.15d"]),
    (M::SuspectEndsAtEot, &["701.60", "701.60a"]),
    (M::SuspectCanBlock, &["701.60c"]),
    (M::RepeatSuspectReapplies, &["701.60d"]),
    (M::RingBearerCondIgnored, &["701.54e"]),
    (M::ManifestFaceUp, &["701.40", "701.40a", "701.40e", "708.1"]),
    (M::DreadNoGraveyard, &["701.62", "701.62a"]),
    (M::SpellTurnsFaceUp, &["701.40g", "701.58g"]),
    (M::AttachReverted, &["701.3", "701.3a"]),
    // The equip ability's attach never happens (CR 301.5b; its one citer
    // cites no other id of the row above).
    (M::AttachReverted, &["301.5b"]),
    (M::EquipReattaches, &["701.3c"]),
    (M::UnattachIgnored, &["701.3d"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DreadRefusedCardStays,
        &["701.62a", "701.40f"],
        &[
            "a-real-card-that-cannot-be-manifested-goes-to-the-graveyard-with-the-other",
            "a-real-creature-card-that-cannot-be-manifested-goes-to-the-graveyard-with-the-other",
            "a-real-last-card-of-the-library-that-cannot-be-manifested-goes-to-the-graveyard",
        ],
    ),
    (
        M::RingChosenAnyBearer,
        &["701.54a"],
        &["no-creature-is-chosen-while-the-old-ring-bearer-is-no-creature"],
    ),
    (
        M::ScryOrderSeenMidway,
        &["401.2"],
        &[
            "a-scry-of-six-orders-both-ends-out-of-sight",
            "a-real-scry-of-seven-orders-both-ends-out-of-sight",
        ],
    ),
    (
        M::ScryTopChangesMidway,
        &["401.2"],
        &[
            "a-scry-of-six-orders-both-ends-out-of-sight",
            "a-real-scry-of-seven-orders-both-ends-out-of-sight",
        ],
    ),
    (
        M::ScryOrderSeen,
        &["401.2"],
        &[
            "a-real-scry-of-two-hides-the-cards-from-who-had-seen-them",
            "a-real-scry-that-sends-one-of-two-to-the-bottom-hides-which",
            "a-real-surveil-of-two-hides-the-kept-cards-from-who-had-seen-them",
        ],
    ),
    (
        M::CounteredAlwaysToYard,
        &["701.6a"],
        &[
            "a-real-countered-spell-goes-where-the-counterspell-says",
        ],
    ),
    // The two scenarios in which a suspected creature is suspected no longer.
    (M::UnsuspectIgnored, &["701.60a"], &["suspect-grants-menace-and-prevents-blocking", "a-real-second-suspect-adds-nothing-and-one-end-ends-it"]),
    // The countered spells that go to a graveyard: a spell that can't be
    // countered, or an aftermath half (exiled however it leaves the stack),
    // never reaches the point.
    (
        M::CounteredToExile,
        &["701.6", "701.6a"],
        &[
            "a-countered-spell-triggers-wherever-it-goes",
            "a-spell-triggers-when-it-is-countered",
            "a-countered-spell-links-the-card-that-paid-to-nothing",
            "a-countered-spell-goes-to-its-owners-graveyard",
            "a-real-counterspell-puts-the-countered-spell-in-its-owners-graveyard",
            "a-real-modal-spell-with-a-payment-runs-its-last-mode-and-counters-an-unpaid-spell",
            "counter-removes-a-spell-from-the-stack",
            "a-countered-adventure-goes-to-its-owners-graveyard",
            "a-countered-commander-cast-counts",
        ],
    ),
    // The `EXILE` op from a hand and a graveyard; a replacement's exile is
    // another path.
    (
        M::ExileOnlyFromPlay,
        &["701.13a"],
        &["exile-takes-an-object-from-any-zone"],
    ),
    // The mills of the `MILL` op and of a replacement's mill rows; a real
    // card's mill into a set register is another path.
    (
        M::MillOneCard,
        &["701.17", "701.17a"],
        &[
            "mill-puts-the-top-cards-into-the-graveyard",
            "milling-more-than-the-library-mills-what-is-there",
            "a-milled-card-that-shuffles-itself-back-last-leaves-the-others-milled",
            "a-real-prevention-of-damage-you-deal-to-an-opponent-mills-each-opponent",
            "a-real-milled-card-is-no-permanent-that-would-die",
        ],
    ),
    // Only the scenario whose countered spell is controlled by another seat
    // can see the wrong graveyard.
    (
        M::CounterToControllersYard,
        &["701.6b"],
        &["a-countered-spell-goes-to-its-owners-graveyard"],
    ),
    (
        M::MilledCardLost,
        &["701.17c"],
        &["a-milled-card-is-found-in-the-graveyard"],
    ),
    // The mill of a card whose replacement shuffles it back, by a real
    // spell: the cards milled after it go to the graveyard.
    (
        M::MilledCardLost,
        &["701.17a"],
        &["a-milled-card-that-shuffles-itself-back-on-top-leaves-the-others-milled"],
    ),
    (
        M::TransformOneWay,
        &["701.27a"],
        &["transform-turns-the-same-object-over"],
    ),
    (
        M::TransformNewObject,
        &["701.27c"],
        &["transform-turns-the-same-object-over"],
    ),
    (
        M::SpellBackFaceEnters,
        &["701.27j"],
        &["a-spell-with-a-spell-back-face-goes-to-the-graveyard-when-put-transformed"],
    ),
    (
        M::SpellBackFaceEnters,
        &["701.28h"],
        &["a-spell-with-a-spell-back-face-goes-to-the-graveyard-when-put-converted"],
    ),
    // The goads written with the scenario word that cross their goader's
    // next turn.
    (
        M::GoadNeverEnds,
        &["701.15", "701.15a"],
        &[
            "a-goad-lasts-until-its-goaders-next-turn",
            "a-goaded-creature-may-attack-its-goader-when-none-else-is-left",
        ],
    ),
    // The scenario word's tempt, which a real card's tempt does not use.
    (
        M::RingKeepsOldBearer,
        &["701.54", "701.54a"],
        &["the-ring-tempts-you-chooses-and-replaces-your-ring-bearer"],
    ),
    (
        M::RingStuckAtOne,
        &["701.54c"],
        &[
            "a-phased-out-blocker-escapes-the-ring-sacrifice",
            "the-ring-emblem-gains-all-four-abilities",
        ],
    ),
    (
        M::RingTemptNeedsCreature,
        &["701.54d"],
        &["the-ring-tempts-you-triggers-even-with-no-creatures"],
    ),
    (
        M::RingBearerOfNobody,
        &["701.54a"],
        &[
            "a-real-saga-mills-the-power-of-the-chosen-ring-bearer",
            "a-real-land-entering-tempts-only-a-player-with-no-ring-bearer",
            "a-real-horror-keeps-its-token-while-it-is-the-ring-bearer",
            "a-real-creature-draws-when-another-creature-is-chosen",
        ],
    ),
    // Only a library with no card reaches the point.
    (
        M::DreadEmptySilent,
        &["701.62b"],
        &["manifest-dread-triggers-even-on-an-empty-library"],
    ),
    (
        M::DreadNamesNoCard,
        &["701.62a"],
        &[
            "a-real-creature-gives-back-the-card-that-a-manifested-dread-put-away",
            "a-real-manifested-dread-that-could-manifest-neither-card-gives-back-one-of-two",
        ],
    ),
    (
        M::SaddledAgainIsHeard,
        &["702.171b"],
        &[
            "a-real-mount-mills-the-first-time-it-becomes-saddled-in-a-turn",
            "a-real-mount-that-another-card-saddles-again-does-not-mill-again",
        ],
    ),
    (
        M::FaceDownPutIsPlain,
        &["708.3"],
        &[
            "a-real-lord-puts-the-creature-cards-it-milled-face-down-as-artifact-creatures",
            "a-real-craft-puts-the-top-two-cards-of-the-player-it-hit-face-down",
            "a-real-saga-puts-the-creature-cards-it-exiled-face-down",
            "a-real-planeswalker-puts-chosen-cards-from-the-hand-face-down-as-five-fives",
            "a-real-treefolk-returns-a-creature-face-down-as-a-forest",
        ],
    ),
    (M::FaceDownPutTurnsUpForMana, &["708.3"], &["a-creature-card-a-real-effect-put-face-down-has-no-way-up-for-its-mana-cost"]),
    (
        M::FaceDownSubtypeDropped,
        &["708.3"],
        &[
            "a-real-lord-puts-the-creature-cards-it-milled-face-down-as-artifact-creatures",
            "a-real-treefolk-returns-a-creature-face-down-as-a-forest",
            "a-token-copy-of-a-real-face-down-artifact-creature-is-one-too",
        ],
    ),
    (
        M::FaceCanIgnoresRules,
        &["701.27g"],
        &["a-real-transform-if-you-do-skips-when-second-trigger-cannot-transform"],
    ),
];

/// The module each engine point breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::CounteredAlwaysToYard, "gx-core::exec"),
    (M::CounteredToExile, "gx-core::exec"),
    (M::CounterToControllersYard, "gx-core::exec"),
    (M::ExileOnlyFromPlay, "gx-core::exec"),
    (M::ExileToYard, "gx-state::event"),
    (M::IndestructibleStopsSacrifice, "gx-core::exec"),
    (M::MillOneCard, "gx-core::exec::library"),
    (M::MillShortDoesNothing, "gx-core::exec::library"),
    (M::MillShortStops, "gx-core::exec::library"),
    (M::MilledCardLost, "gx-core::exec::library"),
    (M::ScryZeroLooks, "gx-core::exec::library"),
    (M::SurveilZeroLooks, "gx-core::exec::library"),
    (M::ScryOrderSeen, "gx-core::exec::library"),
    (M::ScryOrderSeenMidway, "gx-core::exec::library"),
    (M::ScryTopChangesMidway, "gx-core::exec::library"),
    (M::RevealMovesCard, "gx-core::exec"),
    (M::RevealTwiceHides, "gx-state::event"),
    (M::ShuffleKeepsReveal, "gx-state::event"),
    (M::TransformNoop, "gx-core::exec::faces"),
    (M::ConvertNoop, "gx-core::exec::faces"),
    (M::TransformOneWay, "gx-core::exec::faces"),
    (M::TransformNewObject, "gx-state::event"),
    (M::PlainCardsTurn, "gx-core::exec::faces"),
    (M::SpellFacesTurn, "gx-core::exec::faces"),
    (M::StaleTransformRuns, "gx-core::exec::faces"),
    (M::SpellBackFaceEnters, "gx-core::exec::library"),
    (M::ConvertIgnoresCantTransform, "gx-core::replace"),
    (M::TransformsReadAsTapped, "gx-view::trig_index"),
    (M::ExertUntapsAnyway, "gx-core::control::step"),
    (M::MonstrousSurvivesLeaving, "gx-state::event"),
    (M::OneGoaderCounts, "gx-core::control::combat"),
    (M::RepeatGoadAddsRequirement, "gx-core::control::combat"),
    (M::GoadNeverEnds, "gx-view::ce"),
    (M::SuspectEndsAtEot, "gx-core::exec"),
    (M::UnsuspectIgnored, "gx-core::exec"),
    (M::SuspectCanBlock, "gx-view::chars"),
    (M::RepeatSuspectReapplies, "gx-core::exec"),
    (M::RingKeepsOldBearer, "gx-core::exec"),
    (M::RingStuckAtOne, "gx-core::exec"),
    (M::RingTemptNeedsCreature, "gx-core::exec"),
    (M::RingBearerCondIgnored, "gx-core::control::combat"),
    (M::RingBearerOfNobody, "gx-core::control::combat"),
    (M::RingChosenAnyBearer, "gx-core::control::combat"),
    (M::ManifestFaceUp, "gx-core::exec"),
    (M::DreadNoGraveyard, "gx-core::exec"),
    (M::DreadRefusedCardStays, "gx-core::exec"),
    (M::DreadEmptySilent, "gx-core::exec"),
    (M::DreadTriggerSilent, "gx-core::trigger::program"),
    (M::DreadNamesNoCard, "gx-core::exec"),
    (M::SaddledAgainIsHeard, "gx-core::exec::status"),
    (M::SpellTurnsFaceUp, "gx-core::exec::faces"),
    (M::AttachReverted, "gx-core::exec::attach"),
    (M::EquipReattaches, "gx-core::exec::attach"),
    (M::UnattachIgnored, "gx-core::exec::attach"),
    (M::FaceDownPutIsPlain, "gx-core::exec::library"),
    (M::FaceDownSubtypeDropped, "gx-view::chars::subtype"),
    (M::FaceDownPutTurnsUpForMana, "gx-core::control::special"),
    (M::FaceCanIgnoresRules, "gx-core::exec::faces"),
];
