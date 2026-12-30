// group: CombatReads + HOMES + SCOPED + POINTS
//! Engine points: what a rule about attacking or blocking reads of its source, of a choice, or of
//! the players and permanents it names (CR 508.1c, 508.1d, 509.1a, 509.1b), behind
//! `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md, "Engine points").

group! {
    CombatReads;
    /// Nobody has to attack one of the players that a rule names by a quality (wrong, CR 508.1d).
    AttackOneOfUnread,
    /// The player with the most life is sought among all, not among the opponents (wrong, CR 508.1d).
    MostLifeAmongAllPlayers,
    /// Who can't attack some planeswalkers of a player can't attack any (wrong, CR 508.1c).
    AttackBanOnSomeIsOnAll,
    /// An attacker is compared with no source, so a number of the blocker is not there (wrong, CR 509.1b).
    BlockedAttackerReadWithoutSource,
    /// The colour chosen for the source is not read (wrong, CR 508.1c, 607.2d).
    CombatCheckChoiceUnread,
    /// A number of the enchanted creature is read of the Aura (wrong, CR 509.1b).
    HostNumberOfTheSource,
    /// One more for each is one more (wrong, CR 509.1a).
    BlockExtraEachIsOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackOneOfUnread, "attack-one-of-unread"),
    (M::MostLifeAmongAllPlayers, "most-life-among-all-players"),
    (M::AttackBanOnSomeIsOnAll, "attack-ban-on-some-is-on-all"),
    (
        M::BlockedAttackerReadWithoutSource,
        "blocked-attacker-read-without-source",
    ),
    (M::CombatCheckChoiceUnread, "combat-check-choice-unread"),
    (M::HostNumberOfTheSource, "host-number-of-the-source"),
    (M::BlockExtraEachIsOne, "block-extra-each-is-one"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackOneOfUnread,
        &["508.1d"],
        &["a-real-creature-attacks-the-opponent-with-the-most-life-though-its-player-has-less"],
    ),
    (
        M::MostLifeAmongAllPlayers,
        &["508.1d"],
        &["a-real-creature-attacks-the-opponent-with-the-most-life"],
    ),
    (
        M::AttackBanOnSomeIsOnAll,
        &["508.1c"],
        &["a-real-planeswalker-keeps-creatures-from-its-own-kind-alone"],
    ),
    (
        M::BlockedAttackerReadWithoutSource,
        &["509.1b"],
        &["a-real-creature-does-not-block-power-above-its-own"],
    ),
    (
        M::CombatCheckChoiceUnread,
        &["508.1c"],
        &["a-real-enchantment-keeps-the-chosen-colour-from-its-controller"],
    ),
    (
        M::HostNumberOfTheSource,
        &["509.1b"],
        &["a-real-cursed-creature-does-not-block-power-of-its-toughness"],
    ),
    (
        M::BlockExtraEachIsOne,
        &["509.1a"],
        &["a-real-creature-blocks-one-more-for-each-equipment-on-it"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackOneOfUnread, "gx-core::control::combat"),
    (M::MostLifeAmongAllPlayers, "gx-core::target"),
    (M::AttackBanOnSomeIsOnAll, "gx-core::control::combat"),
    (
        M::BlockedAttackerReadWithoutSource,
        "gx-core::control::combat",
    ),
    (M::CombatCheckChoiceUnread, "gx-core::control::combat"),
    (M::HostNumberOfTheSource, "gx-core::filter_cx"),
    (M::BlockExtraEachIsOne, "gx-core::control::combat"),
];
