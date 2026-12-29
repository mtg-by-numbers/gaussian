// group: DamageBody + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::damage_body`: the engine points ([`POINTS`]) of what a
//! permanent does in place of damage or of a draw, or after preventing all the damage (issue 7753; CR 614.6, 615.5).

group! {
    DamageBody;
    /// The damage is replaced or prevented, and nothing is done for it (wrong, CR 614.6, 615.5).
    BodyDropped,
    /// Counters put, or the text followed, for damage of several sources at one time are an event for each
    /// (wrong, CR 614.5, 615.5, 700.1).
    BodyPerSource,
    /// Two of them may share the damage of several sources at one time (wrong, CR 616.1).
    ChosenPerSource,
    /// The draw is replaced, and nothing is done for it (wrong, CR 614.6).
    DrawBodyDropped,
    /// A card drawn before the draw step is the first one drawn in it (wrong, CR 504.1).
    EarlierDrawIsFirst,
    /// A number read as the damage would be dealt is 0: none is added or prevented (wrong, CR
    /// 614.1a, 615.1).
    BodyNumberIgnored,
    /// The replacement applies whatever the amount and the source of the damage (wrong, CR 614.1a).
    BodyAnyDamage,
    /// Two colourless creatures, or two multicoloured ones, share a colour (wrong, CR 105.2).
    BodySharesNoColour,
    /// "Can't draw more than one card each turn" stops every draw outside the player's draw step (wrong, CR 121.2b).
    DrawLimitOfTheStep,
    /// A choice to draw two cards is offered to a player who may draw one (wrong, CR 121.2b).
    DrawLimitOffersSeveral,
    /// The last loss of a check with a text in its place: the game's end waits for the text (CR 104.2a).
    TextOutlivesGame,
    /// A creature explores or connives and a player scries whatever an effect has in place of it (wrong, CR 614.6).
    ActNotReplaced,
    /// An effect on one keyword action takes the place of every one (wrong, CR 614.1a).
    ActAnyAction,
    /// "Scry that many" in place of a scry is told no number (wrong, CR 614.6).
    ActNumberUnread,
    /// A permanent that left explores or connives with nobody as who controlled it (wrong, CR 701.44c, 701.50c).
    GoneActsForNobody,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BodyDropped, "replaced-damage-body-dropped"),
    (M::BodyPerSource, "replaced-damage-body-per-source"),
    (M::ChosenPerSource, "replaced-damage-body-chosen-per-source"),
    (M::DrawBodyDropped, "replaced-draw-body-dropped"),
    (M::EarlierDrawIsFirst, "draw-before-the-step-is-its-first"),
    (M::BodyNumberIgnored, "replaced-damage-body-number-ignored"),
    (M::BodyAnyDamage, "replaced-damage-body-any-damage"),
    (M::BodySharesNoColour, "replaced-damage-shares-no-colour"),
    (M::DrawLimitOfTheStep, "draw-limit-of-the-step"),
    (M::DrawLimitOffersSeveral, "draw-limit-offers-several"),
    (M::TextOutlivesGame, "text-in-place-outlives-the-game"),
    (M::ActNotReplaced, "keyword-action-not-replaced"),
    (M::ActAnyAction, "keyword-action-of-any-kind"),
    (M::ActNumberUnread, "keyword-action-number-unread"),
    (M::GoneActsForNobody, "gone-permanent-acts-for-nobody"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TextOutlivesGame,
        &["614.6"],
        &["who-chooses-a-resolved-text-for-their-loss-wins-when-everybody-loses", "who-chooses-an-artifacts-text-for-their-loss-wins-when-everybody-loses", "who-chooses-between-two-texts-for-their-loss-wins-when-everybody-loses", "who-replaces-their-loss-wins-when-everybody-loses"],
    ),
    (
        M::BodyDropped,
        &["614.6", "615.5"],
        &[
            "a-real-creature-gets-counters-instead-of-damage",
            "a-real-knight-makes-tokens-of-the-damage-her-creature-would-deal-a-player",
            "two-real-attackers-mill-instead-of-dealing-combat-damage",
            "a-real-artifact-exiles-a-players-library-instead-of-damage",
            "a-real-creature-trades-counters-for-tokens-as-its-damage-is-prevented",
            "a-real-angel-shuffles-the-creature-it-fights-into-its-owners-library",
            "a-real-instant-makes-tokens-for-all-the-combat-damage-of-one-time",
            "a-real-doctor-has-a-creature-lose-its-counters-instead-of-being-destroyed",
            "a-real-red-aura-is-sacrificed-instead-of-its-land",
            "a-real-instant-has-a-player-draw-seven-instead-of-losing",
            "a-real-creature-draws-before-each-connive",
            "a-real-creature-makes-another-explore-twice",
            "a-real-enchantment-has-each-explore-begin-with-a-scry",
            "a-player-chooses-between-two-real-effects-on-a-scry",
            "a-real-enchantment-has-a-gone-creature-explore-after-a-scry",
            "a-real-enchantments-own-explore-and-its-other-side",
        ],
    ),
    (M::ActNotReplaced, &["614.6"], &["a-real-creature-draws-before-each-connive", "a-real-creature-makes-another-explore-twice", "a-real-enchantment-has-each-explore-begin-with-a-scry", "a-player-chooses-between-two-real-effects-on-a-scry", "a-real-enchantment-has-a-gone-creature-explore-after-a-scry", "a-real-enchantments-own-explore-and-its-other-side"]),
    (M::ActNotReplaced, &["616.1"], &["a-player-chooses-between-two-real-effects-on-an-explore"]),
    (M::ActAnyAction, &["614.6"], &["a-real-enchantment-has-a-gone-creature-explore-after-a-scry"]),
    (M::ActNumberUnread, &["614.6"], &["a-player-chooses-between-two-real-effects-on-a-scry"]),
    (M::GoneActsForNobody, &["701.44c", "701.50c"], &["a-real-enchantment-has-a-gone-creature-explore-after-a-scry"]),
    (
        M::BodyDropped,
        &["614.1a"],
        &["a-real-mutant-heals-what-it-was-dealt-before-as-it-is-dealt-damage"],
    ),
    (
        M::BodyPerSource,
        &["614.5"],
        &["a-real-creature-blocked-by-two-gets-its-counters-in-one-event"],
    ),
    (
        M::BodyPerSource,
        &["615.5"],
        &["two-players-real-instants-make-tokens-one-after-the-other"],
    ),
    (
        M::ChosenPerSource,
        &["616.1"],
        &["one-of-two-real-enchantments-takes-all-the-damage-of-one-time"],
    ),
    (
        M::DrawBodyDropped,
        &["614.6"],
        &[
            "a-real-creature-draws-in-place-of-each-draw-of-an-opponent",
            "a-real-creature-makes-a-token-in-place-of-each-draw-of-an-opponent",
            "a-real-enchantment-takes-a-counter-in-place-of-a-draw-by-choice",
        ],
    ),
    (
        M::EarlierDrawIsFirst,
        &["504.1"],
        &["cards-drawn-in-the-upkeep-are-not-the-first-of-the-draw-step"],
    ),
    (
        M::BodyNumberIgnored,
        &["614.1a", "615.1"],
        &[
            "a-real-creature-adds-its-power-to-the-noncombat-damage-of-your-sources",
            "a-real-enchantment-adds-its-counters-to-the-damage-of-your-sources",
            "a-real-equipment-prevents-as-much-damage-as-you-have-creatures",
            "a-real-instant-makes-every-damage-of-the-turn-two",
            "a-real-hydra-trades-a-counter-for-each-damage-while-it-has-one",
        ],
    ),
    (
        M::BodyAnyDamage,
        &["614.1a", "615.1"],
        &[
            "a-real-ruling-makes-four-or-more-damage-three-before-or-after-a-doubling",
            "a-real-ward-lowers-only-big-damage-of-instants-and-sorceries-to-its-player",
            "a-real-giant-prevents-the-small-damage-of-each-source",
            "a-real-giant-prevents-small-damage-unless-it-is-doubled-first",
            "a-real-accord-prevents-damage-between-two-creatures-of-one-colour",
        ],
    ),
    (
        M::DrawLimitOfTheStep,
        &["121.2b"],
        &[
            "a-real-spirit-lets-every-player-draw-one-card-in-each-turn",
            "a-real-elf-limits-the-draws-of-its-opponents-alone",
        ],
    ),
    (
        M::DrawLimitOffersSeveral,
        &["121.2b"],
        &[
            "a-real-offer-of-more-draws-than-the-turn-allows-is-not-made",
            "a-real-number-of-draws-stops-at-what-each-player-may-draw",
        ],
    ),
    (
        M::BodySharesNoColour,
        &["105.2"],
        &[
            "two-real-colourless-creatures-share-no-colour-and-hurt-each-other",
            "two-real-creatures-of-two-colours-each-share-none-of-them",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BodyDropped, "gx-core::replace::body"),
    (M::BodyPerSource, "gx-core::replace::body"),
    (M::ChosenPerSource, "gx-core::replace::body"),
    (M::DrawBodyDropped, "gx-core::replace::body"),
    (M::EarlierDrawIsFirst, "gx-core::control::step::draws"),
    (M::BodyNumberIgnored, "gx-core::replace::body"),
    (M::BodyAnyDamage, "gx-core::replace::body"),
    (M::BodySharesNoColour, "gx-core::replace::body"),
    (M::DrawLimitOfTheStep, "gx-core::replace::drawn"),
    (M::DrawLimitOffersSeveral, "gx-core::replace::drawn"),
    (M::TextOutlivesGame, "gx-core::control::sba"),
    (M::ActNotReplaced, "gx-core::replace"),
    (M::ActAnyAction, "gx-core::replace::qual"),
    (M::ActNumberUnread, "gx-core::replace::body"),
    (M::GoneActsForNobody, "gx-core::act::lki"),
];
