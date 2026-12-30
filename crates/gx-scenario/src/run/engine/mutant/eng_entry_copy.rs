// group: EngEntryCopy + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_entry_copy`: the engine points for a permanent that
//! enters as a copy of another (CR 614.1c, 614.12, 707.2, 707.5, 707.6, 603.6a). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngEntryCopy;
    /// The copy's record is written by a batch of its own after the entering batch, so what
    /// watches the entry sees the printed card: the copied card's "enters" trigger never fires
    /// (CR 603.6a, 614.12).
    LateCopyRecord,
    /// The copy also takes the size the copied permanent has now above its printed one, as the
    /// size effect on it this turn and its counters are copiable values (wrong, CR 707.2).
    PumpedCopy,
    /// The copy enters as the printed card does, with the printed entry and not the copied
    /// card's: the counters the copied card enters with are not put on it (wrong, CR 614.12, 707.6).
    PrintedEntryKept,
    /// The copied card's own "may enter as a copy" is dropped, so a copy of a permanent that
    /// copied nothing is not asked again (wrong, CR 707.5, 614.5).
    CopyAsksOnce,
    /// A permanent that only leads back to what the entry already was is offered again, so a player
    /// who always takes the same one is asked without end (wrong, CR 733.2).
    OffersHadStates,
    /// What the entry already was is read without its tapped state: the same land is not offered
    /// once more though now it enters tapped (wrong, CR 614.12).
    ChainBlindToTapped,
    /// A declined second question takes back the "enters tapped" of the first answer
    /// (wrong, CR 614.12).
    DeclinedLosesTapped,
    /// The copy has the static abilities of its own printed card and not the copied card's, so a
    /// copied "creatures you control get +1/+1" pumps nobody (wrong, CR 707.2, 707.5).
    PrintedStatics,
    /// The copy lacks the haste its entry says it has, so the artifact that came under its
    /// controller's control this turn cannot attack (wrong, CR 707.9a).
    CopyHasNoHaste,
    /// A copy that devours what it copies has the values of its top card alone (wrong, CR 707.2).
    CopyDevoursItsValues,
    /// What a copy devours counts by the top card alone when the batch makes a patch for it (wrong, CR 702.140e).
    NewPatchHidesTheLowerCard,
    /// A copy that lasts until end of turn lasts for as long as it stays on the battlefield, so
    /// the artifact never turns back (wrong, CR 614.1c).
    CopyLastsForGood,
    /// Only a permanent that entered as a copy has the copied card's static abilities: a creature
    /// a resolved spell made a copy keeps its own printed ones, so the ability the copied card
    /// grants to tokens is lost (wrong, CR 707.2, 613.1f).
    SpellCopyKeepsPrintedStatics,
    /// A creature that becomes a copy of a face-down creature keeps the static abilities of its
    /// own printed card, a counted size among them (wrong, CR 707.2, 708.2a).
    FaceDownCopyKeepsStatics,
    /// A token that only has a double-faced card's copiable values turns
    /// over as if it had the card's two faces (wrong, CR 707.8a, 712.9).
    SingleFacedTokenTurns,
    /// A token copy with an exception has no front face, so a copy of a back face has mana
    /// value 0 (wrong, CR 707.8a, 712.6d).
    ExceptionLosesFrontFace,
    /// A permanent that copies a back face has the mana value of that card's front face, not
    /// 0 (wrong, CR 712.6d, 202.3b).
    CopiedBackKeepsFrontCost,
    /// A token copy of a double-faced card that copies a back face has the mana value of the copied
    /// card's front face, not 0 (wrong, CR 202.3b, 707.8a).
    CopiedBackTokenHasFrontCost,
    /// A token that is created as a copy of a card that may enter as a copy is never asked what to copy and
    /// enters as the printed card (wrong, CR 707.5, 614.12).
    TokenCopyNotAsked,
    /// Of cards in graveyards only those in the chooser's own may be copied, though the text says "a
    /// graveyard" (wrong, CR 404.1).
    CopyLooksInOneGraveyard,
    /// Any card in the graveyard may be copied, though the text asks for one put there from the
    /// battlefield this turn (wrong, CR 700.4).
    CopyIgnoresArrival,
    /// The counters a permanent has as a copy are on it whatever it copies, though the text says "if it's a
    /// creature" or "if you control that creature" (wrong, CR 614.12).
    CopyCountersUntested,
    /// The counters a text adds to the copy are on a permanent that copied nothing too (wrong, CR 614.1c).
    CopyCountersWithoutCopy,
    /// The counters a text adds to the copy stay when it goes on to be a copy of something else (wrong, CR 707.9e).
    CopyCountersOfBothTexts,
    /// What a permanent copies has the X that the copier was cast with (wrong, CR 707.5, 107.3g).
    CopiedCardHasTheCopiersX,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LateCopyRecord, "entry-copy-after-the-triggers"),
    (M::PumpedCopy, "entry-copy-takes-the-pump"),
    (M::PrintedEntryKept, "entry-copy-keeps-printed-entry"),
    (M::CopyAsksOnce, "entry-copy-asks-once"),
    (M::OffersHadStates, "entry-copy-offers-had-states"),
    (M::ChainBlindToTapped, "entry-copy-chain-blind-to-tapped"),
    (M::DeclinedLosesTapped, "entry-copy-declined-loses-tapped"),
    (M::PrintedStatics, "entry-copy-statics-printed"),
    (M::CopyHasNoHaste, "entry-copy-has-no-exceptions"),
    (M::CopyDevoursItsValues, "entry-copy-keeps-no-patch"),
    (M::NewPatchHidesTheLowerCard, "entry-reads-no-card-under-a-new-patch"),
    (M::CopyLastsForGood, "entry-copy-lasts-for-good"),
    (M::SpellCopyKeepsPrintedStatics, "copy-statics-entry-record-only"),
    (
        M::FaceDownCopyKeepsStatics,
        "face-down-copy-keeps-printed-statics",
    ),
    (M::SingleFacedTokenTurns, "single-faced-token-copy-turns"),
    (M::ExceptionLosesFrontFace, "copy-exception-loses-front-face"),
    (M::CopiedBackKeepsFrontCost, "copied-back-face-keeps-front-cost"),
    (M::CopiedBackTokenHasFrontCost, "copied-back-token-has-front-cost"),
    (M::TokenCopyNotAsked, "entry-copy-skips-tokens"),
    (M::CopyLooksInOneGraveyard, "entry-copy-own-graveyard-only"),
    (M::CopyIgnoresArrival, "entry-copy-ignores-arrival"),
    (M::CopyCountersUntested, "entry-copy-counters-untested"),
    (M::CopyCountersWithoutCopy, "entry-copy-counters-without-copy"),
    (M::CopyCountersOfBothTexts, "entry-copy-counters-of-both-texts"),
    (M::CopiedCardHasTheCopiersX, "copied-card-has-the-copiers-x"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const ASKED_AGAIN: &str = "a-copy-of-a-permanent-that-copied-nothing-is-asked-again";
const LAST_TEXT: &str = "a-real-copier-that-copies-a-copier-has-only-the-counters-of-the-last-text";
const X_THEN_CREATURE: &str =
    "a-real-copier-with-x-that-copies-a-plain-copier-and-then-a-creature-has-no-counters";
const ENDS: &str = "two-copiers-that-copied-nothing-are-each-copied-once-and-the-asking-ends";
const ONCE_MORE: &str = "a-choice-that-adds-tapped-offers-the-same-permanent-once-more";
const STAYS_TAPPED: &str = "a-tapped-copy-stays-tapped-when-the-copied-cards-own-copy-is-declined";
const LORD_COPY: &str = "a-permanent-that-entered-as-a-copy-has-the-copied-static-ability";
const LORD_SHAPE: &str = "a-creature-that-entered-as-a-copy-of-a-lord-pumps";
const DEVOURS_LESS: &str = "a-real-clone-of-a-merged-creature-devours-one-less-when-an-owner-leaves";
const DEVOURS_UNDER: &str = "a-real-clone-with-an-exception-devours-by-the-card-under-the-top";
const DEVOURED: &str = "a-real-clone-of-a-merged-creature-devours-the-creature-it-copies";
const HASTY: &str = "a-copy-with-haste-that-just-entered-may-attack";
const TEMPORARY: &str = "a-copy-that-lasts-until-end-of-turn-is-the-artifact-again";
const SPELL_COPY: &str = "a-spell-made-copy-has-the-copied-static-ability-that-grants-mana";
const SPELL_COPY_ENDS: &str = "a-spell-made-copy-that-ends-no-longer-has-the-copied-static-ability";
const NO_CREATURE: &str = "a-real-copy-of-a-land-has-no-counters-for-a-creature";
const MORE_LOYALTY: &str = "a-real-copy-of-a-planeswalker-has-one-loyalty-counter-more";
const YOUR_CREATURE: &str = "a-real-copy-of-a-creature-you-control-has-a-shield-counter";
const NO_COPY: &str = "a-real-copier-that-copies-nothing-has-no-counters-of-the-copy";
const ANY_YARD: &str = "a-real-creature-enters-as-a-copy-of-a-card-in-any-graveyard";
const DIED: &str = "a-real-creature-copies-a-card-put-into-a-graveyard-from-the-battlefield-this-turn";
const NOT_DIED: &str = "a-real-creature-does-not-copy-a-card-put-into-a-graveyard-from-a-hand";
const COPIED: &str = "a-permanent-that-enters-as-a-copy-has-the-entry-and-trigger-of-the-copied-card";

const FD_SIZE: &str =
    "a-counted-size-is-gone-when-it-becomes-a-copy-of-a-face-down-creature";
const FD_BONUS: &str = "a-printed-bonus-is-gone-when-it-becomes-a-copy-of-a-face-down-creature";
const FD_TOKEN: &str = "a-copy-of-a-face-down-token-has-no-counted-size";
const FACE_TOKEN: &str =
    "a-token-copy-of-a-copy-of-a-double-faced-permanent-is-single-faced";
const BACK_TOKEN: &str = "a-real-token-copy-with-an-exception-of-a-back-face-keeps-its-front-cost";
const BACK_AGAIN: &str = "a-real-copy-of-a-token-copy-of-a-back-face-keeps-its-front-cost";
const BACK_SPIRIT: &str = "a-real-disturb-aura-makes-a-spirit-copy-of-a-back-face-with-its-front-cost";
const BACK_GUEST: &str =
    "a-real-token-copy-of-a-double-faced-card-that-copies-a-back-face-has-mana-value-0";
const BACK_GUEST_MIRROR: &str = "a-real-token-copy-with-an-exception-of-a-double-faced-card-that-copies-a-back-face-has-mana-value-0";
const BACK_CLONE: &str = "a-real-permanent-that-copies-a-back-face-has-mana-value-0";
const FACE_TOKEN_NIGHT: &str =
    "a-token-copy-of-a-copy-of-a-daybound-permanent-does-not-turn-at-night";

const TOKEN_ASKED: &str =
    "a-real-token-copy-of-a-permanent-that-copied-nothing-is-asked-what-to-copy";
const TOKEN_DECLINES: &str = "a-real-token-copy-that-declines-to-copy-enters-as-printed";
const TOKENS_CHOOSE: &str = "each-of-two-real-token-copies-chooses-what-it-copies";
const TOKENS_EXCEPT: &str =
    "each-of-two-real-token-copies-has-the-exception-of-the-copy-it-chooses";
const TOKEN_THEIRS: &str =
    "a-real-token-copy-another-player-creates-is-that-players-choice";
const TOKEN_AURA: &str = "a-real-token-copy-that-enters-as-an-aura-chooses-its-host";
const TOKEN_AGAIN: &str =
    "a-real-token-copy-that-copies-a-permanent-that-copied-nothing-is-asked-again";
const TOKEN_LEFT: &str = "a-player-who-leaves-while-a-real-token-copy-asks-creates-nothing";
const TOKEN_NO_HOST: &str =
    "a-real-token-copy-of-an-aura-with-nothing-to-enchant-is-not-created";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::LateCopyRecord, &["614.12"], &[COPIED]),
    (
        M::FaceDownCopyKeepsStatics,
        &["708.2a"],
        &[FD_SIZE, FD_BONUS, FD_TOKEN],
    ),
    (M::PumpedCopy, &["707.5"], &[COPIED]),
    (M::PrintedEntryKept, &["614.12"], &[COPIED]),
    (M::CopyAsksOnce, &["707.5"], &[ASKED_AGAIN]),
    (M::OffersHadStates, &["707.5"], &[ENDS]),
    (
        M::TokenCopyNotAsked,
        &["707.5"],
        &[
            TOKEN_ASKED,
            TOKEN_DECLINES,
            TOKENS_CHOOSE,
            TOKENS_EXCEPT,
            TOKEN_THEIRS,
            TOKEN_AURA,
            TOKEN_AGAIN,
            TOKEN_LEFT,
            TOKEN_NO_HOST,
        ],
    ),
    (M::ChainBlindToTapped, &["707.5"], &[ONCE_MORE]),
    (M::DeclinedLosesTapped, &["614.12"], &[STAYS_TAPPED]),
    (M::PrintedStatics, &["707.5"], &[LORD_COPY, LORD_SHAPE]),
    (M::CopyHasNoHaste, &["707.9a"], &[HASTY]),
    (
        M::CopyDevoursItsValues,
        &["702.82a", "707.2"],
        &[
            DEVOURED,
            "a-real-token-copy-of-a-merged-creature-devours-what-it-copies",
            "a-real-first-copy-devours-what-a-second-copy-copies",
            "a-real-copy-with-devour-keeps-values-when-copied-owner-leaves",
        ],
    ),
    (M::NewPatchHidesTheLowerCard, &["702.140e"], &[DEVOURS_LESS, DEVOURS_UNDER]),
    (M::CopyLastsForGood, &["614.1c"], &[TEMPORARY]),
    (M::SpellCopyKeepsPrintedStatics, &["613.1f", "613.1a"], &[SPELL_COPY, SPELL_COPY_ENDS]),
    (M::SingleFacedTokenTurns, &["701.27a"], &[FACE_TOKEN]),
    (M::ExceptionLosesFrontFace, &["707.9"], &[BACK_TOKEN, BACK_AGAIN, BACK_SPIRIT]),
    (M::CopiedBackKeepsFrontCost, &["707.9"], &[BACK_CLONE]),
    (M::CopiedBackTokenHasFrontCost, &["707.9"], &[BACK_GUEST, BACK_GUEST_MIRROR]),
    (
        M::SingleFacedTokenTurns,
        &["702.145c"],
        &[FACE_TOKEN_NIGHT],
    ),
    (M::CopyLooksInOneGraveyard, &["707.5"], &[ANY_YARD]),
    (M::CopyCountersUntested, &["614.12"], &[NO_CREATURE, MORE_LOYALTY, YOUR_CREATURE]),
    (M::CopyCountersWithoutCopy, &["614.12"], &[NO_COPY]),
    (
        M::CopiedCardHasTheCopiersX,
        &["707.5"],
        &[
            "a-copy-cast-with-four-of-a-serpent-that-has-an-x-has-four-counters-and-not-eight",
            "a-copy-cast-with-five-counts-the-number-less-x-of-what-it-copies-with-x-zero",
            "a-copy-cast-with-three-makes-no-tokens-by-the-x-of-what-it-copies",
            "a-copier-cast-with-three-that-copies-another-and-then-a-creature-has-no-counters",
        ],
    ),
    (M::CopyCountersOfBothTexts, &["707.9e"], &[LAST_TEXT, X_THEN_CREATURE]),
    (M::CopyIgnoresArrival, &["707.5"], &[DIED, NOT_DIED]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LateCopyRecord, "gx-core::act::entering::copying"),
    (M::PumpedCopy, "gx-core::act::entering::copying"),
    (M::PrintedEntryKept, "gx-core::act::entering::copying"),
    (M::CopyAsksOnce, "gx-core::act::entering::copying"),
    (M::TokenCopyNotAsked, "gx-core::act::entering::own"),
    // The rule row's home: "enters as a copy" is a replacement effect, and the point leaves the
    // one of a created token out (CR 707.5, 614.1c).
    (M::TokenCopyNotAsked, "gx-core::replace"),
    (M::OffersHadStates, "gx-core::act::entering::copying"),
    (M::ChainBlindToTapped, "gx-core::act::entering::copying"),
    (M::DeclinedLosesTapped, "gx-core::act::entering::copying"),
    (M::PrintedStatics, "gx-view::ce::statics"),
    (M::CopyHasNoHaste, "gx-core::act::entering::copying"),
    (M::CopyDevoursItsValues, "gx-core::act::entering::copying"),
    (M::NewPatchHidesTheLowerCard, "gx-core::act::entering::copying"),
    (M::CopyLastsForGood, "gx-core::act::entering::copying"),
    (M::SpellCopyKeepsPrintedStatics, "gx-view::ce::statics"),
    (M::SingleFacedTokenTurns, "gx-view::chars::copy"),
    (M::CopyLooksInOneGraveyard, "gx-core::control::replace"),
    (M::CopyIgnoresArrival, "gx-core::control::replace"),
    (M::CopyCountersUntested, "gx-core::act::entering::copying"),
    (M::CopyCountersWithoutCopy, "gx-core::act::entering::copying"),
    (M::CopyCountersOfBothTexts, "gx-core::act::entering::copying"),
    (M::CopiedCardHasTheCopiersX, "gx-core::act::entering::copying"),
];
