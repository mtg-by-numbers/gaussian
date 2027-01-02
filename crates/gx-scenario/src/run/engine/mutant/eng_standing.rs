// group: EngStanding + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_standing`: engine points for an intervening "if" about the
//! controller against each opponent (CR 603.4, 119.1, 402.3) and about its party or devotion
//! (CR 700.8a, 700.5), about any player against each other player (CR 102.1) and about a target
//! opponent (CR 601.2c). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")` or a wrong lowering ([`toggle`]), compiled in a debug build only.

group! {
    EngStanding;
    /// "More than each opponent" holds when one is tied (wrong, CR 603.4).
    TieIsMore,
    /// "Than each opponent" holds when it is true of one of them (wrong, CR 603.4).
    OneOpponentIsEnough,
    /// The size of the party or the devotion is not asked for (wrong, CR 603.4).
    OwnTotalIgnored,
    /// The ability's controller is asked about in place of the player who may have more than each
    /// other player (wrong, CR 603.4).
    LeadsReadsController,
    /// A quality of a target that is asked as the ability is activated is asked again on resolution
    /// (wrong, CR 608.2b and the card's ruling).
    AnnouncedAskedAgain,
    /// "More than each other player" in an instruction holds on a tie (wrong, CR 102.1).
    LeadsWithATie,
    /// Each player in turn gains control, not the one with the most (wrong, CR 608.2h).
    LastPlayerGains,
    /// The controller of the ability gains control, not that object's (wrong, CR 608.2h).
    ThatControllerIsYou,
    /// "At least two more" passes for as many (wrong, CR 601.2c).
    LeadIgnored,
}

/// The `crate::toggle::on` name of a variant that breaks the front end or the compiler.
pub const fn toggle(m: M) -> Option<&'static str> {
    Some(match m {
        M::LeadsWithATie => "leads-with-a-tie",
        M::LastPlayerGains => "the-most-gains-is-the-last-player",
        M::ThatControllerIsYou => "that-controller-gains-is-you",
        M::LeadIgnored => "player-lead-ignored",
        _ => return None,
    })
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TieIsMore, "standing-tie-is-more"),
    (M::OneOpponentIsEnough, "standing-one-opponent-is-enough"),
    (M::OwnTotalIgnored, "own-total-condition-ignored"),
    (M::LeadsReadsController, "leads-reads-controller"),
    (M::AnnouncedAskedAgain, "announced-quality-asked-again"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TieIsMore,
        &["603.4"],
        &[
            "a-real-more-cards-in-hand-than-each-opponent-is-false-with-one-tied",
            "a-real-creature-stays-while-two-players-are-tied-for-the-most-cards-in-hand",
        ],
    ),
    (
        M::OneOpponentIsEnough,
        &["603.4"],
        &[
            "a-real-more-cards-in-hand-than-each-opponent-is-false-with-one-tied",
            "a-real-attacker-whose-controller-is-second-in-life-draws-nothing",
            "a-real-enchantment-damages-nobody-in-the-upkeep-of-a-player-with-fewer-lands",
        ],
    ),
    (
        M::OwnTotalIgnored,
        &["700.8a", "700.5"],
        &[
            "a-real-full-party-is-the-controllers-own",
            "a-real-devotion-does-not-count-an-opponents-permanents",
            "a-real-equipment-prevents-damage-only-while-its-controller-has-a-full-party",
        ],
    ),
    (
        M::LeadsReadsController,
        &["603.4", "603.2b"],
        &[
            "a-real-enchantment-damages-the-player-with-the-most-lands-in-their-upkeep",
            "a-real-enchantment-makes-a-saproling-for-the-player-with-the-most-lands-in-their-upkeep",
            "a-real-enchantment-damages-nobody-in-the-upkeep-of-a-player-with-fewer-lands",
            "a-real-enchantment-makes-a-saproling-for-nobody-in-the-upkeep-of-a-player-with-fewer-lands",
        ],
    ),
    (
        M::AnnouncedAskedAgain,
        &["113.3b"],
        &[
            "a-real-ability-still-draws-when-its-target-no-longer-has-more-cards",
            "a-real-ability-still-gains-life-when-its-target-no-longer-has-more",
            "a-real-ability-still-damages-its-target-that-no-longer-has-more-life",
            "a-real-ability-still-makes-a-beast-when-its-target-no-longer-has-more-creatures",
        ],
    ),
    (
        M::LeadsWithATie,
        &["608.2h"],
        &["a-real-angel-does-nothing-for-a-player-who-is-level-with-another"],
    ),
    (
        M::LeadsWithATie,
        &["608.2h"],
        &[
            "a-real-speed-tie-with-controller",
            "a-real-speed-tie-with-another-opponent",
        ],
    ),
    (
        M::LastPlayerGains,
        &["608.2h"],
        &[
            "a-real-creature-goes-to-the-player-with-the-most-creatures",
            "a-real-creature-goes-to-the-player-with-the-most-life",
            "a-real-creature-goes-to-the-player-with-the-most-life-and-the-other-card",
            "a-real-creature-goes-to-the-player-with-the-most-wizards",
            "a-real-creature-goes-to-the-player-with-the-most-cards-in-hand",
        ],
    ),
    (
        M::ThatControllerIsYou,
        &["608.2h", "603.2"],
        &[
            "a-real-rogue-goes-to-the-controller-of-the-creature-it-destroyed",
            "a-real-enchantment-goes-to-the-controller-of-what-it-exiled",
            "a-real-land-goes-to-the-controller-of-a-creature-that-damaged-its-controller",
            "a-real-enchanted-creature-goes-to-the-player-who-targeted-it",
        ],
    ),
    (
        M::LeadIgnored,
        &["113.3b"],
        &[
            "a-real-ability-targets-an-opponent-with-two-more-cards-in-hand",
            "a-real-ability-destroys-a-creature-of-the-opponent-with-two-fewer-creature-cards-in-the-graveyard",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TieIsMore, "gx-core::trigger::cond::compare"),
    (M::OneOpponentIsEnough, "gx-core::trigger::cond::compare"),
    (M::OwnTotalIgnored, "gx-core::trigger::cond"),
    (M::LeadsReadsController, "gx-core::trigger::cond::compare"),
    (M::AnnouncedAskedAgain, "gx-core::target::quality"),
    (M::LeadsWithATie, "gx-compile::routine::players"),
    (M::LastPlayerGains, "gx-front::lower::players::chosen"),
    (M::ThatControllerIsYou, "gx-front::lower::effects"),
    (M::LeadIgnored, "gx-front::lower::players::quality"),
];
