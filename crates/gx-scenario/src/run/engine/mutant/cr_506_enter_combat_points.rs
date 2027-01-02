// group: Cr506EnterCombatPoints + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_506_enter_combat_points`: engine points for
//! the rules on creatures put onto the attack or the block (CR 506.3, 506.4,
//! 508.4, 509.4) that a store-rewriting wrong engine used to prove (#6230). Each
//! variant turns on one `gx_state::mutant` point, a one-line wrong branch in the
//! `ENTER_ATTACKING`, `ENTER_BLOCKING` and `REMOVE_FROM_COMBAT` ops of `gx-core`.
//! Compiled in a debug build only.

group! {
    Cr506EnterCombatPoints;
    /// A noncreature put onto the attack attacks (CR 506.3a).
    NoncreatureEntersAttacking,
    /// A creature under another seat's control put onto the attack attacks (CR 506.3b).
    ForeignCreatureEntersAttacking,
    /// A creature put onto the attack at any permanent attacks it (CR 506.3c).
    UnattackableTargetEnters,
    /// A creature put onto the attack at a seat that left attacks it (CR 508.4b).
    LeftSeatStillAttacked,
    /// A creature put onto the attack never attacks (CR 508.4c).
    EnteredAttackerDropped,
    /// A creature put onto the attack after blockers is blocked (CR 506.3d, 508.4d).
    EnteredAttackerBlocked,
    /// With no attacker declared, a creature put onto the attack has no combat damage step (CR 508.8).
    EnteredAttackerSkipsDamage,
    /// A creature put onto the block for another seat blocks (CR 506.3e).
    ForeignBlockerBlocks,
    /// A creature put onto the block against a non-attacker blocks (CR 509.4a).
    NonAttackerBlocked,
    /// A creature put onto the block never blocks (CR 509.4b).
    EnteredBlockerDropped,
    /// Removing an attacked permanent from combat removes its attackers (CR 506.4c).
    AttackedRemovalDropsAttackers,
    /// What enters attacking attacks only after it has entered, so an effect on attacking
    /// creatures misses it as it enters (CR 508.4, 611.3c).
    AttacksAfterItEntered,
    /// What a replacement adds to tokens that enter attacking attacks only after it has entered
    /// (CR 508.4, 614.1a).
    AddedTokenAttacksLate,
    /// Of many creatures that enter attacking at once, triggers hear only the last few (CR 508.4).
    FirstOfManyUnheard,
    /// A token added to one made for each opponent may attack any of them (CR 508.4, 614.1a).
    TokenForOneAttacksAny,
    /// The tokens added to several, one for each, all attack the opponent of the first (CR 508.4, 614.1a).
    AddedTokensAllLikeTheFirst,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NoncreatureEntersAttacking, "noncreature-enters-attacking"),
    (M::ForeignCreatureEntersAttacking, "foreign-creature-enters-attacking"),
    (M::UnattackableTargetEnters, "unattackable-target-enters"),
    (M::LeftSeatStillAttacked, "left-seat-still-attacked"),
    (M::EnteredAttackerDropped, "entered-attacker-dropped"),
    (M::EnteredAttackerBlocked, "entered-attacker-blocked"),
    (M::EnteredAttackerSkipsDamage, "entered-attacker-skips-damage"),
    (M::ForeignBlockerBlocks, "foreign-blocker-blocks"),
    (M::NonAttackerBlocked, "non-attacker-blocked"),
    (M::EnteredBlockerDropped, "entered-blocker-dropped"),
    (M::AttackedRemovalDropsAttackers, "attacked-removal-drops-attackers"),
    (M::AttacksAfterItEntered, "attacks-after-it-entered"),
    (
        M::AddedTokenAttacksLate,
        "added-token-attacks-after-it-entered",
    ),
    (M::FirstOfManyUnheard, "first-of-many-attackers-unheard"),
    (
        M::TokenForOneAttacksAny,
        "token-made-for-an-opponent-attacks-any",
    ),
    (
        M::AddedTokensAllLikeTheFirst,
        "added-tokens-all-like-the-first",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NoncreatureEntersAttacking,
        &["506.3a"],
        &["a-noncreature-put-onto-the-attack-never-attacks"],
    ),
    (
        M::ForeignCreatureEntersAttacking,
        &["506.3b"],
        &["a-creature-under-another-seats-control-never-attacks"],
    ),
    (
        M::UnattackableTargetEnters,
        &["506.3c", "508.4a"],
        &["a-creature-put-onto-the-attack-at-a-permanent-that-is-not-attackable"],
    ),
    (
        M::LeftSeatStillAttacked,
        &["508.4b"],
        &["a-creature-put-onto-the-attack-at-a-seat-that-left-is-not-attacking"],
    ),
    (
        M::EnteredAttackerDropped,
        &["508.4c"],
        &["a-restricted-creature-put-onto-the-attack-still-attacks"],
    ),
    (
        M::EnteredAttackerBlocked,
        &["506.3d", "508.4d"],
        &["a-creature-put-onto-the-attack-after-blocks-is-unblocked"],
    ),
    (
        M::EnteredAttackerSkipsDamage,
        &["508.8"],
        &[
            "an-attacker-that-was-never-declared-deals-its-damage",
            "a-real-attacker-comes-back-attacking-in-its-players-next-turn",
        ],
    ),
    (
        M::ForeignBlockerBlocks,
        &["506.3e"],
        &["a-creature-put-onto-the-block-for-another-seat-never-blocks"],
    ),
    (
        M::NonAttackerBlocked,
        &["509.4a"],
        &["a-creature-put-onto-the-block-against-a-non-attacker-does-not-block"],
    ),
    (
        M::EnteredBlockerDropped,
        &["509.4b"],
        &["a-restricted-creature-put-onto-the-block-still-blocks"],
    ),
    (
        M::AttackedRemovalDropsAttackers,
        &["506.4c"],
        &["removing-an-attacked-planeswalker-leaves-its-attacker-in-combat"],
    ),
    (
        M::AttacksAfterItEntered,
        &["508.4", "611.3c"],
        &[
            "a-real-creature-put-onto-the-attack-has-the-attackers-bonus-as-it-enters",
            "a-real-copy-put-onto-the-attack-has-the-attackers-bonus-as-it-enters",
            "real-tokens-made-attacking-have-the-attackers-bonus-as-they-enter",
            "a-real-ninja-has-the-attackers-bonus-as-it-enters",
            "a-real-ninja-entering-from-hand-attacking-copies-another-attacker",
            "a-real-sneaked-creature-has-the-attackers-bonus-as-it-enters",
            "real-myriad-copies-have-the-attackers-bonus-as-they-enter",
        ],
    ),
    (
        M::AddedTokenAttacksLate,
        &["611.3c", "614.1a"],
        &["real-tokens-added-to-myriad-have-the-attackers-bonus-as-they-enter"],
    ),
    (
        M::FirstOfManyUnheard,
        &["508.4"],
        &["sixty-four-tokens-that-enter-attacking-are-each-heard"],
    ),
    (
        M::TokenForOneAttacksAny,
        &["508.4"],
        &[
            "a-real-doubled-token-for-an-opponent-attacks-the-same-opponent",
            "a-real-doubled-token-for-an-opponent-is-offered-their-planeswalker-alone",
        ],
    ),
    (
        M::AddedTokensAllLikeTheFirst,
        &["508.4"],
        &[
            "real-tokens-added-to-one-for-each-opponent-attack-each-its-own",
            "real-tokens-added-to-a-doubled-one-for-each-opponent-attack-each-its-own",
            "real-tokens-added-to-one-for-each-opponent-left-attack-each-its-own",
            "a-real-token-added-to-one-at-a-planeswalkers-player-may-attack-it-too",
        ],
    ),
];
