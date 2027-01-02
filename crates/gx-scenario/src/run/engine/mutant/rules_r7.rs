//! `gx-scenario::run::engine::mutant::rules_r7`: engine points for the
//! multiplayer and zones rules chunks (CR 303.4e, 303.4g, 701.19b, 800.1,
//! 800.4c, 802.3a): who controls an Aura when its host changes control, an
//! Aura put onto the battlefield with nothing to enchant, a static ability
//! that regenerates, what makes a game multiplayer, the exile of an object whose control would revert to a
//! departed seat, and a requirement that names no player in a game of
//! several defending players, and the loyalty cap on a `-X` cost's X (CR
//! 606.6). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on
//! for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    RulesR7;
    /// An attached permanent takes its host's controller: an Aura moves
    /// with the creature it enchants when that creature is stolen
    /// (CR 303.4e).
    AttachedFollowsHostControl,
    /// A game is multiplayer by the seats still in it, not by the seats it
    /// began with: a four-seat game down to two skips the first draw
    /// (CR 800.1).
    MultiplayerByLiveSeats,
    /// A requirement that names no player is read as naming the next
    /// opponent in turn order, so only that opponent obeys it (CR 802.3a).
    RequirementNamesNextOpponent,
    /// The CR 800.4c exile of an object whose control would revert to a
    /// departed seat is written straight into the log, past every
    /// replacement effect (CR 614.1a).
    DepartedExileSkipsReplacements,
    /// An Aura card put onto the battlefield, not cast, enters even when
    /// nothing is a legal object for it to enchant (CR 303.4g).
    AuraEntersWithNothingToEnchant,
    /// Only a shield regenerates: a static ability that regenerates its
    /// permanent replaces no destruction (CR 701.19b).
    StaticRegenerationIgnored,
    /// An Aura put onto the battlefield without being cast poses no choice of
    /// what it enchants, though a legal object exists: it enters unattached
    /// (CR 303.4f).
    AuraHostNotChosen,
    /// An Aura put onto the battlefield without being cast looks for a
    /// permanent only: one that enchants a player finds nothing to enchant and
    /// stays where it is (CR 303.4f, 702.5d).
    AuraHostPermanentsOnly,
    /// An object that enters as a copy of an Aura poses no choice of what it
    /// enchants, though a legal object exists: it enters unattached
    /// (CR 303.4f, 707.5).
    AuraCopyHostNotChosen,
    /// A token that is a copy of an Aura token poses no choice of what it
    /// enchants, though a legal object exists: it enters unattached
    /// (CR 303.4f, 707.2).
    TokenCopyHostNotChosen,
    /// An object that enters as a copy of an Aura enters as one even when
    /// nothing is a legal object for it to enchant (CR 303.4g, 707.5).
    AuraCopyEntersWithNothingToEnchant,
    /// An effect that puts a non-Aura onto the battlefield attached to an
    /// object attaches it (CR 303.4h).
    PutAttachedNonAttachmentAttaches,
    /// An effect that puts an Aura onto the battlefield attached to an
    /// object it can't legally enchant lets it enter (CR 303.4i).
    PutAttachedAuraIllegalHostEnters,
    /// An effect that puts a double-faced card onto the battlefield transformed and attached
    /// enters it front-face up instead (CR 712.11a, 303.4h).
    PutAttachedTransformedFrontFace,
    /// An Aura spell enters attached to a target that can't be enchanted by it, and goes away at the
    /// next check (CR 303.4i).
    AuraSpellHostUnasked,
    /// A token created attached to a host enters with no host row, so it
    /// enters unattached (CR 701.7a, 303.4f).
    TokenEntersUnattached,
    /// A `-X` loyalty cost's X is not capped by the loyalty counters: the
    /// announcement offers an X the permanent cannot pay (CR 606.6).
    LoyaltyXUncapped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttachedFollowsHostControl, "attached-follows-host-control"),
    (M::MultiplayerByLiveSeats, "multiplayer-by-live-seats"),
    (
        M::RequirementNamesNextOpponent,
        "requirement-names-next-opponent",
    ),
    (
        M::DepartedExileSkipsReplacements,
        "departed-exile-skips-replacements",
    ),
    (
        M::AuraEntersWithNothingToEnchant,
        "aura-enters-with-nothing-to-enchant",
    ),
    (M::StaticRegenerationIgnored, "static-regeneration-ignored"),
    (M::AuraHostNotChosen, "aura-host-not-chosen"),
    (M::AuraHostPermanentsOnly, "aura-host-permanents-only"),
    (M::AuraCopyHostNotChosen, "aura-copy-host-not-chosen"),
    (M::TokenCopyHostNotChosen, "token-copy-host-not-chosen"),
    (
        M::AuraCopyEntersWithNothingToEnchant,
        "aura-copy-enters-with-nothing-to-enchant",
    ),
    (M::LoyaltyXUncapped, "loyalty-x-uncapped"),
    (M::TokenEntersUnattached, "token-enters-unattached"),
    (
        M::PutAttachedNonAttachmentAttaches,
        "put-attached-non-attachment-attaches",
    ),
    (
        M::PutAttachedAuraIllegalHostEnters,
        "put-attached-aura-illegal-host-enters",
    ),
    (
        M::PutAttachedTransformedFrontFace,
        "put-attached-transformed-front-face",
    ),
    (M::AuraSpellHostUnasked, "aura-spell-host-unasked"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // An Equipment's controller follows its host's (it replaced the fixture
    // `EquipmentFollowsHost`, the same mistake).
    (
        M::AttachedFollowsHostControl,
        &["301.5d"],
        &["an-equipment-keeps-its-controller-when-its-creature-changes-hands"],
    ),
    (
        M::AttachedFollowsHostControl,
        &["303.4e"],
        &[
            "an-aura-keeps-its-controller-when-its-host-is-stolen",
            "an-auras-ability-is-activated-by-the-aura-controller-not-the-hosts",
        ],
    ),
    (
        M::MultiplayerByLiveSeats,
        &["800.1"],
        &["a-game-that-began-with-four-seats-stays-multiplayer"],
    ),
    (
        M::RequirementNamesNextOpponent,
        &["802.3a"],
        &["a-requirement-naming-no-player-is-met-at-any-defender"],
    ),
    (
        M::DepartedExileSkipsReplacements,
        &["800.4c"],
        &[
            "a-departed-controllers-exile-goes-through-replacement-effects",
            "a-departed-controllers-exile-waits-on-a-replacement-choice",
        ],
    ),
    (
        M::AuraEntersWithNothingToEnchant,
        &["303.4g"],
        &["an-aura-put-onto-the-battlefield-with-nothing-to-enchant-stays-where-it-is"],
    ),
    (
        M::StaticRegenerationIgnored,
        &["701.19b"],
        &["a-static-regeneration-replaces-every-destruction"],
    ),
    (
        M::AuraSpellHostUnasked,
        &["303.4i"],
        &[
            "a-real-aura-spell-on-a-land-no-other-aura-may-enchant-never-enters",
            "a-real-commander-aura-spell-that-cant-enchant-its-target-goes-home",
            "real-copies-of-an-aura-spell-that-cant-enchant-their-target-are-not-created",
            "a-real-aura-spell-on-a-guarded-creature-land-leaves-its-guard-there",
        ],
    ),
    (
        M::AuraHostPermanentsOnly,
        &["303.4f"],
        &[
            "a-real-aura-put-onto-the-battlefield-enchants-the-opponent-chosen",
            "a-real-aura-put-onto-the-battlefield-enchants-its-own-controller",
            "a-real-mill-put-offers-a-curse-and-a-bestow-creature-on-an-empty-battlefield",
        ],
    ),
    (
        M::AuraHostNotChosen,
        &["303.4f"],
        &[
            "an-aura-put-onto-the-battlefield-chooses-what-it-enchants",
            "a-real-aura-that-enchants-a-creature-is-offered-no-player",
            "an-aura-put-onto-the-battlefield-with-nothing-to-enchant-stays-where-it-is",
            "a-real-aura-exiled-by-a-creature-that-mutated-enters-on-a-creature-there",
            "a-real-may-put-of-an-aura-with-a-creature-to-enchant-is-asked",
            "a-real-mill-put-offers-an-aura-for-a-creature-with-shroud",
            "a-real-mill-put-offers-an-aura-once-its-player-has-a-creature-for-it",
            "two-real-aura-cards-returning-together-even-each-chooses-a-host",
        ],
    ),
    (
        M::AuraCopyHostNotChosen,
        &["303.4f", "707.5"],
        &["a-card-that-enters-as-a-copy-of-an-aura-is-attached-as-it-enters"],
    ),
    (
        M::TokenCopyHostNotChosen,
        &["303.4f"],
        &[
            "a-token-copy-of-a-role-is-attached-to-what-its-controller-chooses",
            "a-real-token-copy-that-enters-as-an-aura-chooses-its-host",
            "each-real-aura-token-of-one-exile-chooses-its-own-host",
            "two-real-aura-tokens-of-one-effect-without-a-doubler-choose-hosts",
            "a-real-doubler-with-a-real-aura-token-and-a-real-food-token",
            "a-real-aura-token-and-a-real-food-token-of-one-creation-ask-once",
            "two-real-aura-tokens-of-one-doubled-creation-go-on-two-hosts",
            "two-real-aura-tokens-of-one-doubled-creation-go-on-one-host",
            "two-real-aura-tokens-of-one-doubled-creation-with-one-host-are-both-asked",
            "four-real-curse-tokens-of-one-doubled-creation-each-take-a-player",
        ],
    ),
    (
        M::AuraCopyEntersWithNothingToEnchant,
        &["303.4g", "707.5"],
        &[
            "a-card-that-enters-as-a-copy-of-an-aura-with-nothing-to-enchant-goes-to-the-graveyard",
            "a-real-token-copy-of-an-aura-with-nothing-to-enchant-is-not-created",
        ],
    ),
    (
        M::PutAttachedNonAttachmentAttaches,
        &["303.4h"],
        &["a-non-aura-put-onto-the-battlefield-attached-enters-unattached"],
    ),
    (
        M::PutAttachedAuraIllegalHostEnters,
        &["303.4i"],
        &[
            "an-aura-put-onto-the-battlefield-attached-to-an-illegal-host-stays-where-it-is",
            "an-aura-put-onto-the-battlefield-attached-illegally-from-the-stack-goes-to-the-graveyard",
        ],
    ),
    (
        M::PutAttachedTransformedFrontFace,
        &["303.4h"],
        &[
            "a-real-transforming-aura-returns-as-a-curse-attached-to-target-opponent",
            "a-real-transforming-rogue-returns-as-an-aura-attached-to-target-creature",
        ],
    ),
    (
        M::TokenEntersUnattached,
        &["303.4f"],
        &[
            "a-real-spell-creates-a-role-attached-to-its-target",
            "a-real-curse-token-made-by-a-death-doubles-the-life-the-target-opponent-loses",
            "two-real-curse-tokens-of-one-death-are-both-on-the-target-opponent",
        ],
    ),
    (
        M::LoyaltyXUncapped,
        &["606.6"],
        &["a-real-planeswalker-pays-minus-x-loyalty"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttachedFollowsHostControl, "gx-core::control::follow"),
    // The follow writes the host's controller into the attached object's
    // `CONTROLLER` store column (CR 301.5d).
    (M::AttachedFollowsHostControl, "gx-state::store"),
    (M::MultiplayerByLiveSeats, "gx-core::control::turn"),
    (
        M::RequirementNamesNextOpponent,
        "gx-core::control::combat::require",
    ),
    (
        M::DepartedExileSkipsReplacements,
        "gx-core::control::follow",
    ),
    (
        M::AuraEntersWithNothingToEnchant,
        "gx-core::act::entering::aura",
    ),
    (M::StaticRegenerationIgnored, "gx-core::replace::regen"),
    (M::AuraHostNotChosen, "gx-core::act::entering::aura"),
    (M::AuraHostPermanentsOnly, "gx-core::act::entering::aura"),
    (M::AuraSpellHostUnasked, "gx-core::control::resolve::finish"),
    // The row of 303.4i names the other place that asks the same question.
    (
        M::AuraSpellHostUnasked,
        "gx-core::exec::library::put_attached",
    ),
    (M::AuraCopyHostNotChosen, "gx-core::act::entering::aura"),
    (M::TokenCopyHostNotChosen, "gx-core::act::entering::aura"),
    (M::TokenCopyHostNotChosen, "gx-core::control::choose"),
    (
        M::AuraCopyEntersWithNothingToEnchant,
        "gx-core::act::entering::aura",
    ),
    // The rule rows' homes: the point stages no host row for the copy
    // (303.4f), and a copy is an Aura only through the copy replacement
    // (707.5).
    (M::AuraCopyHostNotChosen, "gx-core::control::choose"),
    (M::AuraCopyHostNotChosen, "gx-core::replace"),
    (M::AuraCopyEntersWithNothingToEnchant, "gx-core::replace"),
    // The point stages no host row, so no host choice is posed (the rule
    // row's home, CR 303.4f).
    (M::AuraHostNotChosen, "gx-core::control::choose"),
    (M::AuraHostPermanentsOnly, "gx-core::control::choose"),
    (
        M::PutAttachedNonAttachmentAttaches,
        "gx-core::exec::library::put_attached",
    ),
    (
        M::PutAttachedAuraIllegalHostEnters,
        "gx-core::exec::library::put_attached",
    ),
    (
        M::PutAttachedTransformedFrontFace,
        "gx-core::exec::library",
    ),
    // The front face the point leaves up is no Aura: the row's home (CR 303.4h) lets it enter unattached.
    (
        M::PutAttachedTransformedFrontFace,
        "gx-core::exec::library::put_attached",
    ),
    (M::TokenEntersUnattached, "gx-core::exec::attach"),
    // The point stages no host row for the created token (the rule row's
    // home, CR 303.4f, as for `AuraHostNotChosen`).
    (M::TokenEntersUnattached, "gx-core::control::choose"),
    (
        M::LoyaltyXUncapped,
        "gx-core::control::activate::xcost",
    ),
];
