// group: Cr903CommanderPoints + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_903_commander_points`: engine points
//! for the Commander rules of CR 903 that only a store-rewriting or
//! card-rewriting wrong engine used to prove (#6230). Each variant turns on one
//! `gx_state::mutant` point, a one-line wrong branch where the rule is carried
//! out: the identity life cost (`gx-core`), the Commander game start and its
//! starting life, the mulligan's bottoming, the commander damage tally
//! (`gx-state`), the 704.6c threshold, the 903.9b rules entry and the filter's
//! commander atom (`gx-view`).
//! Compiled in a debug build only.

group! {
    Cr903CommanderPoints;
    /// A life payment for the commanders' colour identity pays 1, not the
    /// number of colours in it (CR 903.4).
    IdentityLifeIsFixed,
    /// A seat with no commander reads as one with a colourless identity, so a
    /// life payment for its identity pays 0 (CR 903.4f).
    IdentityOfNoneIsColourless,
    /// Commanders start in their owners' hands (CR 103.2c, 903.6).
    CommanderStartsInHand,
    /// A Commander game starts at 20 life: the row's life is not read
    /// (CR 103.4c, 119.1c, 903.7).
    CommanderLifeTwenty,
    /// The 903.9b entry hears a commander's move to a library, not to a hand
    /// (CR 903.9b).
    CommanderEntryLibraryOnly,
    /// A commander's draw meets no 903.9b entry: it is drawn with no offer
    /// (CR 903.9b, 121.1).
    CommanderDrawUnheard,
    /// A commander put into a library is offered the command zone again as its owner arranges the cards
    /// (CR 401.4, 903.9b).
    ArrangedCommanderAskedAgain,
    /// An owner's commanders tally their damage in one cell (CR 903.10a).
    CommanderDamageSummed,
    /// A multiplayer or Brawl game's first mulligan counts toward the
    /// bottoming (CR 103.5c, 800.6, 903.12g).
    FirstMulliganCounted,
    /// A Brawl game keeps the Commander damage rule: the threshold is read
    /// from the Commander row (CR 903.12h).
    BrawlDamageLoses,
    /// The commander atom passes every object, so a target filter naming a
    /// commander matches every creature (CR 903.3d).
    CommanderAtomMatchesAnyCreature,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::IdentityLifeIsFixed, "identity-life-is-fixed"),
    (M::IdentityOfNoneIsColourless, "identity-of-none-is-colourless"),
    (M::CommanderStartsInHand, "commander-starts-in-hand"),
    (M::CommanderLifeTwenty, "commander-life-twenty"),
    (M::CommanderEntryLibraryOnly, "commander-entry-library-only"),
    (M::CommanderDrawUnheard, "commander-draw-unheard"),
    (M::ArrangedCommanderAskedAgain, "arranged-commander-asked-again"),
    (M::CommanderDamageSummed, "commander-damage-summed"),
    (M::FirstMulliganCounted, "first-mulligan-counted"),
    (M::BrawlDamageLoses, "brawl-damage-loses"),
    (
        M::CommanderAtomMatchesAnyCreature,
        "commander-atom-matches-any-creature",
    ),
];

/// Rule-wide rows, each as the store-rewriting wrong engine it replaces held
/// it (`CommanderStartsInHand` replaces one that moved the commanders into
/// the libraries after the deal).
pub const ALL: &[(M, &[&str])] = &[
    (M::CommanderStartsInHand, &["903.6", "408.1", "408.3", "103.2c"]),
    (M::CommanderDamageSummed, &["903.10a"]),
    (M::FirstMulliganCounted, &["800.6", "903.12g", "103.5c"]),
    (M::BrawlDamageLoses, &["903.12h"]),
    (M::CommanderAtomMatchesAnyCreature, &["903.3d"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::IdentityLifeIsFixed,
        &["903.4"],
        &["pay-life-equal-to-identity-colours"],
    ),
    (
        M::IdentityOfNoneIsColourless,
        &["903.4f"],
        &["pay-life-identity-unpayable-without-commander"],
    ),
    (
        M::CommanderLifeTwenty,
        &["903.7"],
        &["commander-game-starts-in-command-zone"],
    ),
    // The same mistake is CR 103.4c's and 119.1c's: the Commander row's
    // starting life unread.
    (
        M::CommanderLifeTwenty,
        &["103.4c"],
        &["a-real-commanders-start-all-four-seats-at-forty"],
    ),
    (M::CommanderLifeTwenty, &["119.1c"], &["commander-starts-at-forty"]),
    (
        M::CommanderEntryLibraryOnly,
        &["903.9b"],
        &["commander-bounced-goes-to-command-zone"],
    ),
    (
        M::CommanderDrawUnheard,
        &["903.9b"],
        &[
            "a-commander-drawn-in-the-draw-step-is-offered-the-command-zone",
            "a-commander-among-several-drawn-cards-is-offered-the-command-zone",
        ],
    ),
    (
        M::ArrangedCommanderAskedAgain,
        &["903.9b"],
        &[
            "a-real-commander-put-on-a-library-with-another-land-is-asked-about-once",
            "a-real-commander-arranged-after-another-land-is-asked-about-once",
        ],
    ),
];
