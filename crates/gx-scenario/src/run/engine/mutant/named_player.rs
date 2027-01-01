// group: NamedPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::named_player`: wrong engines of a rule about the one player its permanent
//! names: the one it is attached to, the controller of what it is attached to, or the one it chose (CR 303.4m,
//! 607.2d); and of a limit on the spells of one kind that a player casts each turn (CR 101.2).

group! {
    NamedPlayer;
    /// The rule is about the permanent's controller (wrong, CR 303.4m, 607.2d).
    RuleOfItsControllerInstead,
    /// The rule is about every player (wrong, CR 303.4m, 607.2d).
    EveryPlayerIsNamed,
    /// A ban on all but mana and loyalty abilities stops loyalty abilities too (wrong, CR 606.1).
    LoyaltyIsNoException,
    /// Any spell counts towards a limit on the spells of one kind (wrong lowering, CR 101.2, 601.2i).
    LimitCountsAnySpell,
    /// A ban reads the subtypes listed on a spell, not that it has every creature type (wrong, CR 702.73a).
    ListedSubtypesAlone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RuleOfItsControllerInstead, "named-player-is-controller"),
    (M::EveryPlayerIsNamed, "named-player-is-everyone"),
    (M::LoyaltyIsNoException, "loyalty-ban-exception-unread"),
    (M::ListedSubtypesAlone, "cast-ban-reads-listed-subtypes"),
];

/// The toggle a wrong compile turns on in `gx_compile::toggle`; an engine point has none.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LimitCountsAnySpell => Some("cast-limit-counts-every-spell"),
        _ => None,
    }
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const NAMED: &[&str] = &[
    "a-real-curse-leaves-the-player-it-is-on-only-mana-and-loyalty-abilities",
    "a-real-curse-gives-the-player-it-is-on-one-spell-each-turn",
    "a-real-aura-keeps-the-controller-of-its-creature-from-casting-creature-spells",
    "a-real-artifact-gives-the-opponent-it-chose-a-hand-of-four",
];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::RuleOfItsControllerInstead, &["101.2", "607.2d"], NAMED),
    (M::EveryPlayerIsNamed, &["101.2", "607.2d"], NAMED),
    (
        M::LoyaltyIsNoException,
        &["101.2"],
        &["a-real-curse-leaves-the-player-it-is-on-only-mana-and-loyalty-abilities"],
    ),
    (
        M::LimitCountsAnySpell,
        &["101.2"],
        &[
            "a-real-creature-lets-each-player-cast-one-spell-that-is-not-of-its-type",
            "a-real-nonartifact-spell-limit-allows-artifacts-and-one-nonartifact",
        ],
    ),
    (
        M::ListedSubtypesAlone,
        &["101.2"],
        &["a-real-creature-lets-spells-of-every-creature-type-be-cast-as-its-own-type"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RuleOfItsControllerInstead, "gx-core::control::player_rules"),
    (M::EveryPlayerIsNamed, "gx-core::control::player_rules"),
    (M::LoyaltyIsNoException, "gx-core::control::player_rules"),
    (M::LimitCountsAnySpell, "gx-compile::player_rule"),
    (M::ListedSubtypesAlone, "gx-core::control::cast::ban"),
];
