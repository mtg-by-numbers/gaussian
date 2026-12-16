// group: CrCompileChooseAct + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_choose_act`: the wrong compile
//! of "a player chooses `n` permanents they control, then ..." (CR 608.2d,
//! 609.3), a `toggle::on("name")` branch in `gx-compile` ([`toggle`] names it).

group! {
    CrCompileChooseAct;
    /// The ability's controller makes the choice, whoever the text names as
    /// the chooser (wrong, CR 608.2d).
    ChooserIsController,
    /// The choice takes every candidate, not the `n` the text names (wrong,
    /// CR 609.3).
    ChooseActMovesAll,
    /// The permanents chosen are acted on with the rest (wrong, CR 608.2d).
    ChooseRestIncludesPicks,
    /// Only the controller chooses when each player should (wrong, CR 101.4).
    ChooseRestControllerOnly,
    /// Only the first kind gets a pick list; the others are left unpicked and
    /// sacrificed (wrong, CR 608.2d).
    ChooseKindsFirstOnly,
    /// The controller picks only among their own permanents, not each
    /// player's (wrong, CR 608.2d).
    ChooseKindsOwnOnly,
    /// The choices go round once per kind, not once per player (wrong, CR 101.4).
    ChooseKindsByKind,
    /// "The greatest mana value among" is not read: every creature the chooser
    /// controls is offered (wrong, CR 608.2d).
    ChooseActGreatestIgnored,
    /// The controller chooses at every opponent's turn, not the opponent (wrong,
    /// CR 608.2d, 101.4).
    ChooseEachControllerChooses,
    /// The controller chooses among the first opponent's permanents only
    /// (wrong, CR 608.2d).
    ChooseEachFirstOpponent,
    /// Each player searches, puts and shuffles before the next one chooses
    /// (wrong, CR 101.4).
    EachSearchInTurn,
    /// Each player's chosen cards move before the next player chooses (wrong,
    /// CR 101.4).
    EachChooseMoveInTurn,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChooserIsController,
        &["609.1"],
        &["a-real-edict-asks-the-targeted-seat-to-choose-its-own-creature"],
    ),
    (
        M::ChooseActMovesAll,
        &["609.1"],
        &["a-real-two-lands-return-as-one-pick-list-of-two"],
    ),
    (
        M::ChooseRestIncludesPicks,
        &["609.1", "101.4"],
        &[
            "a-real-up-to-one-choice-of-any-creature-spares-it-and-destroys-the-rest",
            "each-player-keeps-one-creature-and-the-rest-are-destroyed",
        ],
    ),
    (
        M::ChooseRestControllerOnly,
        &["101.4"],
        &["each-player-keeps-one-creature-and-the-rest-are-destroyed"],
    ),
    (
        M::ChooseKindsFirstOnly,
        &["101.4"],
        &[
            "each-player-keeps-one-of-each-kind-they-control-and-sacrifices-the-rest",
            "the-controller-picks-one-of-each-kind-for-every-player-and-the-rest-are-sacrificed",
        ],
    ),
    (
        M::ChooseKindsByKind,
        &["101.4"],
        &["each-player-chooses-in-turn-order-from-the-active-seat-not-the-first-seat"],
    ),
    (
        M::ChooseKindsOwnOnly,
        &["101.4"],
        &["the-controller-picks-one-of-each-kind-for-every-player-and-the-rest-are-sacrificed"],
    ),
    (
        M::ChooseActGreatestIgnored,
        &["609.1"],
        &[
            "a-real-edict-for-the-greatest-value-makes-the-target-choose-among-the-tied",
            "a-real-edict-for-the-greatest-value-offers-only-the-one-that-is-greatest",
        ],
    ),
    (
        M::ChooseEachControllerChooses,
        &["609.1"],
        &["a-real-chapter-has-each-opponent-choose-their-own-greatest-value-and-return-them-together"],
    ),
    (
        M::ChooseEachFirstOpponent,
        &["609.1"],
        &["a-real-arrival-trigger-has-the-controller-choose-each-opponents-greatest-power"],
    ),
    (
        M::EachSearchInTurn,
        &["101.4"],
        &["a-real-each-player-search-chooses-in-turn-order-then-all-put-together"],
    ),
    (
        M::EachChooseMoveInTurn,
        &["101.4"],
        &[
            "a-real-each-opponent-exiles-a-card-chooses-in-turn-order-then-all-exile-together",
            "a-real-each-player-puts-a-graveyard-creature-onto-the-battlefield-after-all-have-chosen",
            "a-real-each-player-may-put-a-card-from-their-hand-onto-the-battlefield-all-at-once",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChooserIsController, "gx-compile::routine::choose_act"),
    (M::ChooseActMovesAll, "gx-compile::routine::choose_act"),
    (M::ChooseRestIncludesPicks, "gx-compile::routine::choose_act::rest"),
    (M::ChooseRestControllerOnly, "gx-compile::routine::choose_act::rest"),
    (M::ChooseKindsFirstOnly, "gx-compile::routine::choose_act::kinds"),
    (M::ChooseKindsOwnOnly, "gx-compile::routine::choose_act::kinds"),
    (M::ChooseKindsByKind, "gx-compile::routine::choose_act::kinds"),
    (M::ChooseActGreatestIgnored, "gx-front::lower::lanes::choose_act"),
    (M::ChooseEachControllerChooses, "gx-compile::routine::choose_act::each"),
    (M::ChooseEachFirstOpponent, "gx-compile::routine::choose_act::each"),
    (M::EachSearchInTurn, "gx-compile::routine::players::together"),
    (M::EachChooseMoveInTurn, "gx-compile::routine::players::chosen"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ChooserIsController => "chooser-is-controller",
        M::ChooseActMovesAll => "choose-act-moves-all",
        M::ChooseRestIncludesPicks => "choose-rest-includes-picks",
        M::ChooseRestControllerOnly => "choose-rest-controller-only",
        M::ChooseKindsFirstOnly => "choose-kinds-first-only",
        M::ChooseKindsOwnOnly => "choose-kinds-own-only",
        M::ChooseKindsByKind => "choose-kinds-by-kind",
        M::ChooseActGreatestIgnored => "choose-act-greatest-ignored",
        M::ChooseEachControllerChooses => "choose-each-controller-chooses",
        M::ChooseEachFirstOpponent => "choose-each-first-opponent",
        M::EachSearchInTurn => "each-search-in-turn",
        M::EachChooseMoveInTurn => "each-choose-move-in-turn",
    }
}
