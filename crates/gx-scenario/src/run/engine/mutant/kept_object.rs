// group: KeptObject + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::kept_object`: wrong engines for an object that an ability chose and
//! its source keeps (`gx-prog::chosen`; CR 607.2d, 400.7), and for a choice made as the source transforms
//! (CR 701.27i). Compiled in a debug build only.

group! {
    KeptObject;
    /// Nobody is chosen as the source transforms (wrong, CR 701.27i).
    TransformChoiceSkipped,
    /// The source forgets the object it chose (wrong, CR 607.2d).
    Unkept,
    /// Every object but the chosen one is the chosen one (wrong, CR 607.2d).
    AnyOther,
    /// What the source keeps of an object that left stays, for a later object of the same tag (wrong, CR 400.7).
    Stays,
}

/// The `toggle` name of each wrong compile, for `Mutation::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::TransformChoiceSkipped => Some("transform-choice-dropped"),
        M::Unkept => Some("chosen-object-unkept"),
        M::AnyOther => Some("chosen-object-is-any-other"),
        M::Stays => None,
    }
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::Stays, "chosen-object-stays-chosen")];

/// None is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TransformChoiceSkipped,
        &["701.27i"],
        &[
            "a-real-chosen-creature-and-chosen-seat-follow-the-source",
            "a-real-chosen-seat-concedes-in-four-player-and-controller-wins",
            "a-real-second-source-keeps-its-own-chosen-creature",
            "a-real-source-that-returned-keeps-only-its-new-choice",
            "a-real-source-that-transforms-twice-keeps-its-creature-and-chooses-again",
            "a-real-two-seats-left-by-loss-do-not-end-the-game",
            "a-real-two-seats-left-do-not-end-the-game",
        ],
    ),
    (
        M::Unkept,
        &["607.2d"],
        &[
            "a-real-both-leave-at-once-and-the-chosen-trigger-still-triggers",
            "a-real-chosen-creature-and-chosen-seat-follow-the-source",
            "a-real-chosen-token-is-one-of-two-alike",
            "a-real-kept-choice-outlasts-the-phasing-of-both",
            "a-real-source-that-returned-keeps-only-its-new-choice",
            "a-real-source-that-transforms-twice-keeps-its-creature-and-chooses-again",
        ],
    ),
    (
        M::AnyOther,
        &["607.2d"],
        &[
            "a-real-chosen-creature-and-its-card-return-are-two-objects",
            "a-real-chosen-token-is-one-of-two-alike",
            "a-real-second-source-keeps-its-own-chosen-creature",
            "a-real-source-gone-before-it-chooses-still-spares-the-chosen-creature",
        ],
    ),
    (
        M::Stays,
        &["400.7"],
        &["a-real-chosen-creature-left-twice-is-not-the-chosen-one"],
    ),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TransformChoiceSkipped, "gx-compile::enter"),
    (M::Unkept, "gx-compile::routine::keyword_act::chosen"),
    (M::AnyOther, "gx-compile::filter"),
    (M::Stays, "gx-view::ce::linked"),
];
