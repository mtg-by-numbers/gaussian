// group: LeaveAtOnce + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::leave_at_once`: the engine points for players who leave while permanents
//! are on their way onto the battlefield (`gx-core::control::replace::rebuild`; CR 800.4a, 800.4b). Each is a
//! cold wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"),
//! compiled in a debug build only.

group! {
    LeaveAtOnce;
    /// What a second leaver's objects were about to do stays in the batch (wrong, CR 800.4a).
    SecondLeaverKeepsItsRows,
    /// A creature that left with its owner still asks for its pick list (wrong, CR 800.4a).
    PickListOutlivesItsCreature,
    /// A card revealed for a creature that left with its owner is still shown (wrong, CR 800.4a).
    AmplifyShowsForACreatureThatLeft,
    /// Cards a leaver was putting onto the battlefield still enter (wrong, CR 800.4b).
    LeaverStillPutsCardsDown,
    /// A departure undoes the picks of the players still in the game (wrong, CR 800.4a).
    DepartureUndoesEveryPick,
    /// A borrowed creature its leaving controller picked is still sacrificed (wrong, CR 800.4a).
    LeaversBorrowedPickStays,
    /// A chosen permanent that went back to its owner is still sacrificed or tapped for the player who chose it (wrong, CR 701.21a, 118.3, 118.12).
    ReturnedPickStillSacrificed,
    /// An owed departure (after a payment rollback, lose-the-game op, or replacement) leaves lent picks in the sacrifice set (wrong, CR 118.12, 701.21a, 800.4a).
    OwedDepartureKeepsLentPick,
    /// Scanning a set register's next use reads past `RET` into a later branch (wrong, CR 101.4, 608.2c).
    SetUseReadsPastRet,
    /// A pick that left with its owner still counts for the player choosing (wrong, CR 608.2d).
    DepartedPickStillCounts,
    /// A departed player's choice among their own objects is made by another player among theirs (wrong, CR 800.4g).
    LeaversOwnChoicePassesOn,
    /// A player who has left stays on a list of players and in its picks (wrong, CR 800.4a).
    DepartedSeatStillOffered,
    /// A player who has left is asked for the order of copies that left with them (wrong, CR 800.4a).
    LeaverOrdersTheCopies,
    /// A controller who has left is asked who makes a departed player's choice (wrong, CR 800.4g).
    DepartedControllerNamesTheChooser,
    /// A choice whose controller has left is made by nobody, so its first answer counts (wrong, CR 800.4g, 800.4h).
    DepartedControllersChoiceDropped,
    /// A choice already on the table does not build its list again when a player leaves, so an object that came back with the departure is not offered (wrong, CR 610.3, 800.4a).
    ChoiceListNotBuiltAgain,
    /// A rebuilt list skips the bar on what can't be sacrificed, so a returned barred card is offered (wrong, CR 614.17b, 608.2d).
    ReturnedCardNotPruned,
    /// A pick among the creatures of a set register keeps the list made before a player left (wrong, CR 610.3, 800.4a).
    SetListNotBuiltAgain,
    /// An open choice is read again only when an exile ended with the departure, so a creature that goes back to its owner as a control effect ends is not offered (wrong, CR 800.4a).
    OpenListWaitsForAnExileReturn,
    /// A question the text jumps past, once a departure leaves one candidate, is still asked (wrong, CR 608.2d).
    JumpedPastQuestionIsStillAsked,
    /// Picks that no longer keep the pick's rule together after a departure are kept (wrong, CR 608.2d).
    PicksKeptPastTheirRule,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::SecondLeaverKeepsItsRows,
        "second-leaver-keeps-its-rows",
    ),
    (
        M::PickListOutlivesItsCreature,
        "pick-list-outlives-its-creature",
    ),
    (
        M::AmplifyShowsForACreatureThatLeft,
        "amplify-shows-for-a-creature-that-left",
    ),
    (
        M::LeaverStillPutsCardsDown,
        "leaver-still-puts-cards-down",
    ),
    (M::DepartureUndoesEveryPick, "departure-undoes-every-pick"),
    (M::LeaversBorrowedPickStays, "leavers-borrowed-pick-stays"),
    (M::ReturnedPickStillSacrificed, "returned-pick-still-sacrificed"),
    (M::OwedDepartureKeepsLentPick, "owed-departure-keeps-lent-pick"),
    (M::SetUseReadsPastRet, "set-use-reads-past-ret"),
    (M::DepartedPickStillCounts, "departed-pick-still-counts"),
    (
        M::LeaversOwnChoicePassesOn,
        "leavers-own-choice-passes-on",
    ),
    (M::DepartedSeatStillOffered, "departed-seat-still-offered"),
    (M::LeaverOrdersTheCopies, "leaver-orders-the-copies"),
    (
        M::DepartedControllerNamesTheChooser,
        "departed-controller-names-the-chooser",
    ),
    (
        M::DepartedControllersChoiceDropped,
        "departed-controllers-choice-dropped",
    ),
    (
        M::ChoiceListNotBuiltAgain,
        "choice-list-not-built-again",
    ),
    (M::ReturnedCardNotPruned, "returned-card-not-pruned"),
    (M::SetListNotBuiltAgain, "set-list-not-built-again"),
    (
        M::OpenListWaitsForAnExileReturn,
        "open-list-waits-for-an-exile-return",
    ),
    (
        M::JumpedPastQuestionIsStillAsked,
        "jumped-past-question-is-still-asked",
    ),
    (M::PicksKeptPastTheirRule, "picks-kept-past-their-rule"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SecondLeaverKeepsItsRows,
        &["800.4"],
        &["a-bystander-and-then-the-player-who-chooses-a-replacement-leave-at-once"],
    ),
    (
        M::PickListOutlivesItsCreature,
        &["800.4"],
        &[
            "a-creature-that-counts-revealed-cards-leaves-with-its-owner-at-its-question",
            "a-creature-that-devours-leaves-with-its-owner-at-its-question",
        ],
    ),
    (
        M::AmplifyShowsForACreatureThatLeft,
        &["800.4"],
        &["a-card-revealed-for-a-creature-that-leaves-with-its-owner-is-not-shown"],
    ),
    (
        M::LeaverStillPutsCardsDown,
        &["800.4"],
        &[
            "a-player-who-puts-other-players-cards-down-leaves-and-the-cards-stay",
            "a-player-who-puts-cards-down-leaves-while-a-copy-is-chosen-and-the-cards-stay",
        ],
    ),
    (
        M::DepartureUndoesEveryPick,
        &["800.4"],
        &[
            "a-creature-chosen-for-an-each-player-sacrifice-leaves-with-its-owner",
        ],
    ),
    (
        M::LeaversBorrowedPickStays,
        &["800.4"],
        &["a-borrowed-creature-chosen-by-a-player-who-leaves-is-not-sacrificed"],
    ),
    (
        M::ReturnedPickStillSacrificed,
        &["701.21a", "118.3", "118.12"],
        &[
            "a-creature-that-goes-back-to-its-owner-is-not-sacrificed-for-the-player-who-chose-it",
            "a-real-offer-of-two-creatures-is-off-when-one-goes-back-to-its-owner",
            "a-real-offer-of-two-creatures-that-both-go-back-to-their-owner-is-not-paid",
            "a-real-offer-to-tap-a-creature-is-off-when-it-goes-back-to-its-owner",
            "a-lent-pick-stays-off-after-a-payment-rolls-back",
            "a-lent-pick-is-off-when-its-lender-leaves-during-a-payment",
            "a-player-whose-lent-sacrifice-goes-back-still-loses-life-under-unless",
            "a-chooser-who-leaves-after-picking-lent-creatures-does-not-pay-the-offer",
            "a-tap-offer-still-triggers-when-another-player-taps-after-a-lent-pick-goes-back",
            "a-player-still-choosing-two-sacrifices-owes-another-when-one-goes-back",
            "a-player-done-choosing-two-sacrifices-does-not-choose-again-when-one-goes-back",
        ],
    ),
    (
        M::OwedDepartureKeepsLentPick,
        &["118.12"],
        &["a-lent-pick-stays-off-after-a-payment-rolls-back"],
    ),
    (
        M::SetUseReadsPastRet,
        &["101.4"],
        &["a-set-counted-before-ret-keeps-a-lent-pick-despite-a-later-branch"],
    ),
    (
        M::DepartedPickStillCounts,
        &["800.4"],
        &[
            "a-land-chosen-to-untap-leaves-with-its-owner-and-another-is-chosen",
            "a-player-whose-chosen-creature-leaves-with-its-owner-chooses-another",
        ],
    ),
    (
        M::LeaversOwnChoicePassesOn,
        &["800.4g"],
        &[
            "a-target-who-leaves-at-the-choice-of-a-creature-they-control-passes-it-to-nobody",
            "a-target-who-leaves-at-the-choice-of-a-creature-to-exile-leaves-it-undone",
            "a-target-who-leaves-at-the-choice-of-a-discard-leaves-it-undone",
            "a-target-who-leaves-at-the-choice-of-a-return-leaves-it-and-its-repeats-undone",
            "a-target-who-leaves-at-the-choice-of-a-sacrifice-leaves-it-undone",
        ],
    ),
    (
        M::DepartedSeatStillOffered,
        &["800.4"],
        &["a-player-who-leaves-during-a-proliferate-can-no-longer-be-chosen"],
    ),
    (
        M::LeaverOrdersTheCopies,
        &["800.4"],
        &[
            "a-player-who-leaves-while-ordering-copies-takes-them-along",
            "a-player-who-leaves-with-one-of-three-copies-ordered-takes-them-along",
        ],
    ),
    (
        M::DepartedControllerNamesTheChooser,
        &["800.4g"],
        &[
            "a-controller-who-leaves-while-naming-who-chooses-leaves-the-choice-to-the-next",
            "a-controller-who-leaves-while-naming-who-chooses-a-pile-leaves-two-empty-piles",
        ],
    ),
    (
        M::DepartedControllersChoiceDropped,
        &["800.4g"],
        &[
            "a-card-of-another-graveyard-is-chosen-by-the-next-player-once-the-abilitys-controller-left",
            "a-choice-passed-on-is-over-when-one-player-is-left",
            "a-colour-is-chosen-by-the-next-player-once-the-abilitys-controller-left",
            "a-colour-is-chosen-by-the-next-player-once-the-spells-controller-left",
            "a-colour-is-chosen-by-the-third-player-once-the-first-two-left",
            "a-controller-who-leaves-while-naming-who-chooses-leaves-the-choice-to-the-next",
            "a-creature-type-is-chosen-by-the-next-player-once-the-spells-controller-left",
        ],
    ),
    (
        M::ChoiceListNotBuiltAgain,
        &["610.3"],
        &[
            "a-card-back-from-a-conceders-permanent-is-offered-at-the-choice-being-made",
            "a-choice-of-up-to-two-offers-a-card-that-came-back-after-one-pick",
        ],
    ),
    (
        M::ReturnedCardNotPruned,
        &["614.17b"],
        &["a-returned-creature-that-cant-be-sacrificed-stays-off-the-open-choice"],
    ),
    (
        M::SetListNotBuiltAgain,
        &["610.3"],
        &[
            "a-total-power-choice-offers-a-card-returned-by-a-departure",
            "a-total-choice-does-not-offer-a-returned-card-that-no-longer-fits",
            "a-total-choice-frees-the-share-of-a-pick-that-left-with-its-player",
            "a-total-choice-keeps-a-pick-made-before-a-departure",
            "a-total-choice-offers-a-return-when-the-leaver-chose-before",
        ],
    ),
    (
        M::OpenListWaitsForAnExileReturn,
        &["800.4a"],
        &["a-choice-within-a-total-offers-a-creature-that-goes-back-to-the-chooser"],
    ),
    (
        M::JumpedPastQuestionIsStillAsked,
        &["608.2d"],
        &["a-choice-of-two-is-not-asked-when-one-left-with-its-owner"],
    ),
    (
        M::PicksKeptPastTheirRule,
        &["608.2d"],
        &["a-pick-that-outgrew-the-total-is-not-kept"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SecondLeaverKeepsItsRows, "gx-core::control::replace"),
    (M::PickListOutlivesItsCreature, "gx-core::control::choose"),
    (
        M::AmplifyShowsForACreatureThatLeft,
        "gx-core::control::replace",
    ),
    (M::LeaverStillPutsCardsDown, "gx-core::act::entering"),
    (M::DepartureUndoesEveryPick, "gx-core::control::choose"),
    (M::LeaversBorrowedPickStays, "gx-core::control::choose"),
    (M::ReturnedPickStillSacrificed, "gx-core::control::leave::lent"),
    (M::OwedDepartureKeepsLentPick, "gx-core::control::leave::batch"),
    (M::SetUseReadsPastRet, "gx-core::exec::choice::forbidden"),
    (M::DepartedPickStillCounts, "gx-core::control::choose"),
    (M::LeaversOwnChoicePassesOn, "gx-core::control::choose"),
    (M::DepartedSeatStillOffered, "gx-core::control::choose"),
    (M::LeaverOrdersTheCopies, "gx-core::control::resolve"),
    (
        M::DepartedControllerNamesTheChooser,
        "gx-core::control::choose",
    ),
    (
        M::DepartedControllersChoiceDropped,
        "gx-core::control::choose",
    ),
    (M::ChoiceListNotBuiltAgain, "gx-core::control::choose"),
    (M::ReturnedCardNotPruned, "gx-core::exec::choice::objs"),
    (M::SetListNotBuiltAgain, "gx-core::control::choose::set"),
    (M::OpenListWaitsForAnExileReturn, "gx-core::control::leave"),
    (M::JumpedPastQuestionIsStillAsked, "gx-core::control::choose::set"),
    (M::PicksKeptPastTheirRule, "gx-core::control::choose::set"),
];
