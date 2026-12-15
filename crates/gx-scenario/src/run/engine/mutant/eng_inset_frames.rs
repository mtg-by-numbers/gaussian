// group: EngInsetFrames + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_inset_frames`: engine points for the
//! inset of an Omen card (CR 721.1 to 721.4) and for unpreparing a permanent
//! (CR 723.3b). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngInsetFrames;
    /// An Omen card lists no cast of its inset (wrong, CR 721.1).
    OmenInsetNotOffered,
    /// An Omen card lists only the cast of its inset, never the card itself
    /// (wrong, CR 721.3).
    OmenCardOnlyAsInset,
    /// The inset's cast is judged by the card's own face, so its cost is the
    /// card's (wrong, CR 721.3a).
    OmenCastableJudgesCard,
    /// An Omen spell on the stack keeps the card's mana value (wrong, CR 721.2).
    OmenSpellKeepsCardCost,
    /// An Omen spell on the stack is also of the card's types (wrong, CR 721.3b).
    OmenSpellKeepsCardTypes,
    /// An omen card off the stack shows the inset's types and mana value
    /// (wrong, CR 721.4).
    OmenShowsInsetOffStack,
    /// Unpreparing a permanent leaves its designation on it (wrong, CR 723.3b).
    UnprepareKeepsDesignation,
    /// Drawing an Omen card counts it as two cards drawn (wrong, CR 721.2c).
    OmenDrawCountsTwo,
    /// Drawing a card with a prepare spell counts it as two cards drawn
    /// (wrong, CR 723.2c).
    PrepareDrawCountsTwo,
    /// Drawing an Adventurer card counts it as two cards drawn (wrong, CR 716.2c).
    AdventureDrawCountsTwo,
    /// A card with no Omen lists an inset to cast (wrong, CR 721.2a).
    InsetOfferedWithoutOmen,
    /// A card with no prepare spell becomes prepared (wrong, CR 723.2a).
    PrepareSpellOnAnyCard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OmenInsetNotOffered, "omen-inset-not-offered"),
    (M::OmenCardOnlyAsInset, "omen-card-only-as-inset"),
    (M::OmenCastableJudgesCard, "omen-castable-judges-card"),
    (M::OmenSpellKeepsCardCost, "omen-spell-keeps-card-cost"),
    (M::OmenSpellKeepsCardTypes, "omen-spell-keeps-card-types"),
    (M::OmenShowsInsetOffStack, "omen-shows-inset-off-stack"),
    (M::UnprepareKeepsDesignation, "unprepare-keeps-designation"),
    (M::OmenDrawCountsTwo, "omen-draw-counts-two"),
    (M::PrepareDrawCountsTwo, "prepare-draw-counts-two"),
    (M::AdventureDrawCountsTwo, "adventure-draw-counts-two"),
    (M::InsetOfferedWithoutOmen, "inset-offered-without-omen"),
    (M::PrepareSpellOnAnyCard, "prepare-spell-on-any-card"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OmenInsetNotOffered,
        &["721.1"],
        &["an-omen-resolves-into-the-library-and-shuffles"],
    ),
    (
        M::OmenCardOnlyAsInset,
        &["721.3"],
        &["an-omen-resolves-into-the-library-and-shuffles"],
    ),
    (
        M::OmenCastableJudgesCard,
        &["721.3a"],
        &["an-omen-spell-has-only-the-omen-characteristics"],
    ),
    (
        M::OmenSpellKeepsCardCost,
        &["721.2"],
        &["an-omen-spell-has-only-the-omen-characteristics"],
    ),
    (
        M::OmenSpellKeepsCardTypes,
        &["721.3b"],
        &["an-omen-spell-has-only-the-omen-characteristics"],
    ),
    (
        M::OmenShowsInsetOffStack,
        &["721.4", "721.2b"],
        &[
            "an-omen-card-is-a-creature-everywhere-but-the-stack",
            "a-token-copy-of-an-omen-card-has-the-omen-card-values",
        ],
    ),
    (
        M::UnprepareKeepsDesignation,
        &["723.3b"],
        &["a-rule-that-unprepares-a-permanent-removes-its-designation"],
    ),
    (
        M::OmenDrawCountsTwo,
        &["721.2c"],
        &["an-omen-card-drawn-is-one-card"],
    ),
    (
        M::PrepareDrawCountsTwo,
        &["723.2c"],
        &["a-prepare-card-drawn-is-one-card"],
    ),
    (
        M::AdventureDrawCountsTwo,
        &["716.2c"],
        &["an-adventurer-card-drawn-is-one-card"],
    ),
    (
        M::InsetOfferedWithoutOmen,
        &["721.2a"],
        &["only-a-card-with-an-omen-lists-an-inset-to-cast"],
    ),
    (
        M::PrepareSpellOnAnyCard,
        &["723.2", "723.2a"],
        &["only-a-card-with-a-prepare-spell-becomes-prepared"],
    ),
    (
        M::PrepareSpellOnAnyCard,
        &["723.2a"],
        &["only-a-card-with-a-prepare-spell-becomes-prepared"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OmenInsetNotOffered, "gx-core::control::cast::faces"),
    (M::OmenCardOnlyAsInset, "gx-core::control::cast::faces"),
    (M::OmenCastableJudgesCard, "gx-core::control::cast::castable"),
    (M::OmenSpellKeepsCardCost, "gx-view::chars"),
    (M::OmenSpellKeepsCardTypes, "gx-view::chars"),
    (M::OmenShowsInsetOffStack, "gx-view::chars"),
    (M::UnprepareKeepsDesignation, "gx-core::exec::prepare"),
    (M::OmenDrawCountsTwo, "gx-core::exec"),
    (M::PrepareDrawCountsTwo, "gx-core::exec"),
    (M::AdventureDrawCountsTwo, "gx-core::exec"),
    (M::InsetOfferedWithoutOmen, "gx-core::control::cast::faces"),
    (M::PrepareSpellOnAnyCard, "gx-core::exec::prepare"),
];
