// group: CopySpell + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::copy_spell`: the wrong engines of a
//! card that copies a spell (CR 707.10, 707.10c, 608.2h, 112.2): wrong
//! lowers/compiles ([`toggle`]) and engine points ([`POINTS`], debug builds only).

group! {
    CopySpell;
    /// The copy is the spell's controller's, not the named player's (CR 112.2).
    CopyBelongsToCaster,
    /// The copy keeps its targets and asks nothing (CR 707.10c).
    RetargetSkipped,
    /// The copy is counted as cast (CR 707.10).
    CopyCountedAsCast,
    /// The same-targets copy asks for new targets all the same (CR 707.10).
    SameCopyAsks,
    /// `NewTargets::Same` lowers with retargeting on (CR 707.10).
    CopySameRetargets,
    /// A trigger copying `EventSubject` copies its own source instead (CR 707.10, 608.2h).
    CopyEventSubjectCopiesSource,
    /// A counted copy expression makes only one copy (CR 707.10, 903.8).
    CopyCountFixedOne,
    /// "Targets only a single" hears a spell with any target that passes (CR 115.9b, 707.10d).
    CastOnlyHearsAny,
    /// A copy for each other object takes any object, legal or not (CR 707.10d).
    CopyToSkipsLegality,
    /// The copy that should target a named object keeps the original's target (CR 707.10e).
    CopyToKeepsTarget,
    /// The copies go on the stack in set order, never asked (CR 707.10d).
    CopyOrderSetOrder,
    /// A creature that gets no copy ends the count, so the others' order is not asked (CR 707.10d).
    CopyOrderCountLost,
    /// A copy for each token made where the text copies once, for "that token" (CR 608.2c, 707.10d).
    CopyForEachMadeToken,
    /// "Each other" creature leaves out nothing: the spell's sole target gets a copy too (CR 115.1, 707.10d).
    CopyKeepsSoleTarget,
    /// A copy for a given player is the ability controller's (CR 707.10d, 112.2).
    CopyToForTheController,
    /// The effect that changes a spell's targets makes no change (CR 115.7a).
    ChangeTargetsLost,
    /// The effect changes the targets of its own ability, not the spell it names (CR 115.7a).
    ChangeTargetsOwnSpell,
    /// "You may choose new targets" is a yes or no first, asked for a spell without a target too (wrong, CR 608.2d).
    NewTargetsAskedFirst,
    /// "Copy that card. You may cast the copy" casts the card itself (CR 707.12).
    CopiedCardIsTheCard,
    /// A card copied three times has one copy (CR 707.12, 707.12a).
    CopiedCardOnce,
    /// A copy that waits in exile to be cast is a card there (wrong, CR 108.2).
    WaitingCopyIsACard,
    /// A token put into a library is one of the cards there until the ability has ended (wrong, CR 108.2b, 111.8).
    LibraryTokenIsACard,
    /// A copy of a spell in hand is offered and counted as a card (wrong, CR 108.2, 701.48a).
    CopyInHandIsACard,
    /// What its original's caster controlled as they cast it was so for a copy too (CR 707.10).
    CopyKeepsAsCast,
    /// "If it's a permanent spell, the copy gains ..." is read the wrong way round (CR 707.10f, 707.9a).
    PermanentCopyGainsNothing,
    /// What "the copy" gains, the spell that was copied gains (CR 707.10f, 608.2c).
    TheCopyIsItsOriginal,
}

const CAST: &str = "a-real-spell-copy-spell-is-not-cast-and-takes-a-new-target";
const SAME: &str = "a-copy-that-keeps-its-targets-asks-nothing";
const OTHER: &str = "a-real-spell-copy-is-controlled-by-the-one-who-copies-it";
const REAL_SAME: &str = "a-real-cast-trigger-copies-permanent-and-targeted-spells-unchanged";
const REAL_DELAYED: &str = "a-real-delayed-copy-trigger-copies-a-countered-spell";
const REAL_ONLY: &str = "a-real-cast-trigger-hears-only-a-spell-with-one-target";
const EACH: &str = "a-real-cast-trigger-copies-a-spell-for-each-other-creature-it-could-target";
const TO: &str = "a-real-cast-trigger-copy-targets-the-named-creature-without-asking";
const ORDER: &str = "a-real-cast-trigger-copies-go-on-the-stack-in-the-order-their-controller-chooses";
const COUNT: &str = "a-copy-for-each-of-two-creatures-is-ordered-though-a-third-gets-none";
const TRIGGERER: &str = "a-copy-controlled-by-the-triggering-player";
const SOLE: &str = "a-real-cast-trigger-copies-a-spell-for-each-creature-but-its-sole-target";
const CHANGED: &str = "a-real-effect-changes-the-target-of-a-spell";
const AIMED: &str = "a-real-spell-aimed-at-a-creature-grows-it-and-may-get-a-new-target";
const THRICE: &str = "a-real-sorcery-copies-an-exiled-card-three-times-and-each-copy-is-cast-or-not";
const EXILED: &str = "a-real-copy-of-each-card-exiled-with-a-permanent-is-cast-or-not";
const TOKEN: &str = "a-real-copy-of-a-creature-card-is-cast-and-becomes-a-token";
const TWICE: &str = "a-real-ability-copies-a-modal-ability-twice-though-its-source-was-its-cost";
const REAL_CMDR: &str = "a-real-delayed-trigger-copies-once-per-commander-cast";

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[
    (M::RetargetSkipped, "copy-spell-keeps-targets"),
    (M::CopyCountedAsCast, "copy-spell-counts-as-cast"),
    (M::SameCopyAsks, "copy-same-targets-asks"),
    (M::CopyToSkipsLegality, "copy-to-skips-legality"),
    (M::CopyToKeepsTarget, "copy-to-keeps-target"),
    (M::CopyOrderSetOrder, "copy-order-set-order"),
    (M::CopiedCardIsTheCard, "copied-card-is-the-card"),
    (M::CopiedCardOnce, "copied-card-once"),
    (M::WaitingCopyIsACard, "waiting-copy-is-a-card"),
    (M::LibraryTokenIsACard, "library-token-is-a-card"),
    (M::CopyInHandIsACard, "copy-in-hand-is-a-card"),
    (M::CopyKeepsAsCast, "copy-keeps-what-was-so-as-cast"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CopyBelongsToCaster, &["707.10c"], &[OTHER]),
    (M::RetargetSkipped, &["707.10c"], &[CAST, REAL_DELAYED, REAL_CMDR]),
    (M::CopyCountedAsCast, &["707.10"], &[CAST, REAL_SAME]),
    (M::SameCopyAsks, &["707.10"], &[SAME, REAL_SAME]),
    (M::CopySameRetargets, &["707.10"], &[REAL_SAME]),
    (
        M::CopyEventSubjectCopiesSource,
        &["707.10", "608.2h"],
        &[REAL_SAME, REAL_DELAYED, REAL_CMDR],
    ),
    (M::CopyCountFixedOne, &["707.10", "903.8"], &[REAL_CMDR, TWICE]),
    (
        M::TheCopyIsItsOriginal,
        &["707.10f"],
        &["a-real-copy-of-a-creature-spell-gains-haste-and-its-own-sacrifice"],
    ),
    (M::CastOnlyHearsAny, &["707.10"], &[REAL_ONLY]),
    (M::CopyToSkipsLegality, &["707.10d"], &[EACH]),
    (M::CopyToKeepsTarget, &["707.10d", "707.10e"], &[EACH, TO]),
    (M::CopyOrderSetOrder, &["707.10d"], &[ORDER]),
    (M::CopyOrderCountLost, &["707.10d"], &[COUNT]),
    (M::CopyForEachMadeToken, &["707.10d"], &["a-real-copy-of-a-spell-targets-one-of-two-tokens-made-for-it"]),
    (M::CopyKeepsSoleTarget, &["707.10d"], &[SOLE]),
    (M::CopyToForTheController, &["707.10d", "112.2"], &[TRIGGERER]),
    (M::ChangeTargetsLost, &["115.7d"], &[CHANGED, AIMED]),
    (M::ChangeTargetsOwnSpell, &["115.7d"], &[CHANGED]),
    (M::NewTargetsAskedFirst, &["115.7d"], &["new-targets-for-a-real-spell-without-a-target-are-not-asked-for"]),
    (M::CopiedCardIsTheCard, &["707.12"], &[THRICE, TOKEN, EXILED]),
    (M::CopiedCardOnce, &["707.12"], &[THRICE]),
    (M::WaitingCopyIsACard, &["108.2"], &["real-copies-that-wait-in-exile-are-not-counted-as-cards", "a-real-copy-that-waits-in-exile-is-no-target-exiled-card", "a-prepared-copy-in-exile-is-not-counted-as-a-card"]),
    (
        M::WaitingCopyIsACard,
        &["704.5d", "108.2b"],
        &[
            "a-real-count-of-cards-in-graveyards-leaves-a-waiting-token-out",
            "a-real-test-for-four-card-types-in-a-graveyard-leaves-a-waiting-token-out",
            "a-real-test-of-the-cards-in-hand-leaves-a-waiting-token-out",
            "a-real-greatest-mana-value-in-a-graveyard-leaves-a-waiting-token-out",
            "a-real-count-of-mana-symbols-in-a-graveyard-leaves-a-waiting-token-out",
            "a-real-test-for-seven-cards-in-a-graveyard-leaves-a-waiting-token-out",
            "a-real-count-of-card-types-in-graveyards-leaves-a-waiting-token-out",
        ],
    ),
    (
        M::LibraryTokenIsACard,
        &["108.2b"],
        &[
            "a-real-token-shuffled-into-a-library-is-not-the-card-exiled-from-its-top",
            "a-real-token-shuffled-into-a-library-is-not-put-onto-the-battlefield-from-its-top",
            "a-real-token-shuffled-into-a-library-is-none-of-the-two-cards-drawn",
            "a-real-token-put-on-top-of-a-library-is-not-the-card-looked-at",
            "a-real-token-shuffled-into-a-library-is-not-one-of-the-two-cards-manifest-dread-looks-at",
        ],
    ),
    (
        M::CopyInHandIsACard,
        &["108.2", "701.48a"],
        &[
            "a-real-spell-copy-in-hand-is-not-offered-for-learn",
            "a-real-spell-copy-beside-a-card-in-hand-is-not-offered-for-learn",
            "a-spell-copy-in-hand-is-not-discarded-at-random",
            "a-spell-copy-in-hand-is-not-discarded-with-the-hand",
            "a-spell-copy-in-hand-is-not-offered-for-discard",
            "a-real-token-in-hand-pays-no-discard-for-a-spell-cast-free",
            "a-real-token-in-hand-pays-no-discard-for-a-creature-spell-cast-free",
            "real-tokens-in-hand-are-not-offered-beside-the-card-to-discard",
        ],
    ),
    (M::CopyKeepsAsCast, &["707.10"], &["a-real-copy-of-a-spell-was-not-cast-so-nothing-was-controlled-as-it-was", "a-real-copy-of-a-countered-spell-was-not-cast-either", "a-real-copy-of-a-copy-was-not-cast"]),
    (M::PermanentCopyGainsNothing, &["707.10f"], &["a-real-copy-of-a-permanent-spell-cast-from-exile-has-haste-and-is-sacrificed", "a-real-paid-copy-of-a-commander-spell-has-haste-and-is-sacrificed-and-none-comes-unpaid"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PermanentCopyGainsNothing, "gx-front::lower::lanes::copy_spell"),
    (M::CopiedCardIsTheCard, "gx-core::exec::sets"),
    (M::CopiedCardOnce, "gx-core::exec::sets"),
    (M::WaitingCopyIsACard, "gx-state::zone"),
    (M::LibraryTokenIsACard, "gx-state::zone"),
    (M::CopyInHandIsACard, "gx-state::zone"),
    (M::CopyKeepsAsCast, "gx-state::event::emit::copies"),
    (M::CopyBelongsToCaster, "gx-compile::routine::copy_spell"),
    (M::RetargetSkipped, "gx-core::exec::faces"),
    (M::CopyCountedAsCast, "gx-core::exec::faces"),
    (M::SameCopyAsks, "gx-core::exec::faces"),
    (M::CopySameRetargets, "gx-front::lower::lanes::copy_spell"),
    (M::CopyEventSubjectCopiesSource, "gx-compile::routine::copy_spell"),
    (M::CopyCountFixedOne, "gx-compile::routine::copy_spell"),
    (M::TheCopyIsItsOriginal, "gx-compile::routine::copy_spell"),
    (M::CastOnlyHearsAny, "gx-compile::layout::targeting"),
    (M::CopyToSkipsLegality, "gx-core::control::resolve::copy_legal"),
    (M::CopyToKeepsTarget, "gx-core::exec::copy_to"),
    (M::CopyOrderSetOrder, "gx-core::exec::copy_order"),
    (M::CopyOrderCountLost, "gx-compile::routine::copy_spell"),
    (M::CopyForEachMadeToken, "gx-compile::routine::copy_spell"),
    (M::CopyKeepsSoleTarget, "gx-compile::routine::guards"),
    (M::CopyToForTheController, "gx-compile::routine::copy_spell"),
    (M::ChangeTargetsLost, "gx-compile::routine::copy_spell"),
    (M::ChangeTargetsOwnSpell, "gx-compile::routine::copy_spell"),
    (M::NewTargetsAskedFirst, "gx-front::lower::lanes::copy_spell"),
];

/// The wrong-compile toggle a variant turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CopyBelongsToCaster => Some("copy-spell-for-the-caster"),
        M::PermanentCopyGainsNothing => Some("permanent-spell-exceptions-lost"),
        M::CopySameRetargets => Some("copy-same-retargets"),
        M::CopyEventSubjectCopiesSource => Some("copy-event-subject-copies-source"),
        M::CopyCountFixedOne => Some("copy-spell-count-fixed-one"),
        M::TheCopyIsItsOriginal => Some("the-copy-read-as-its-original"),
        M::CastOnlyHearsAny => Some("spell-targets-only-dropped"),
        M::CopyOrderCountLost => Some("copy-order-count-lost"),
        M::CopyForEachMadeToken => Some("copy-for-each-made-token"),
        M::CopyKeepsSoleTarget => Some("copy-keeps-sole-target"),
        M::CopyToForTheController => Some("copy-to-for-the-controller"),
        M::ChangeTargetsLost => Some("change-targets-lost"),
        M::ChangeTargetsOwnSpell => Some("change-targets-own-spell"),
        M::NewTargetsAskedFirst => Some("new-targets-asked-first"),
        M::RetargetSkipped
        | M::CopyCountedAsCast
        | M::SameCopyAsks
        | M::CopyToSkipsLegality
        | M::CopyToKeepsTarget
        | M::CopyOrderSetOrder
        | M::CopiedCardIsTheCard
        | M::CopiedCardOnce
        | M::WaitingCopyIsACard
        | M::LibraryTokenIsACard
        | M::CopyInHandIsACard
        | M::CopyKeepsAsCast => None,
    }
}
