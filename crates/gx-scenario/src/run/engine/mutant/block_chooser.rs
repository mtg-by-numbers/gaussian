// group: BlockChooser + HOMES + SCOPED + POINTS
//! Engine points: another player chooses which creatures block, and how (CR 509.1a), and who pays for it
//! (CR 509.1d), docs/hld/16-scenarios.md, "Engine points". Compiled in a debug build only.

group! {
    BlockChooser;
    /// The player whose creatures they are chooses all the same (CR 509.1a).
    BlockChooserUnread,
    /// Of two such effects the first stands, not the last (CR 509.1a).
    BlockChooserIsTheFirst,
    /// Who chooses the blocks has them paid for, and their controller isn't asked (CR 509.1d).
    ForcedBlockCost,
    /// The player who chooses can't leave the game while they are asked (CR 104.3a).
    BlockChooserCannotLeave,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BlockChooserUnread, "block-chooser-unread"),
    (M::BlockChooserIsTheFirst, "block-chooser-is-the-first"),
    (M::ForcedBlockCost, "block-cost-forced"),
    (M::BlockChooserCannotLeave, "block-chooser-cannot-leave"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BlockChooserUnread,
        &["509.1a"],
        &[
            "a-real-attacker-of-four-has-its-player-choose-the-blocks-of-two-opponents",
            "a-real-ability-has-its-player-choose-how-an-opponents-creatures-must-block",
            "a-real-enchantment-has-the-attacking-player-choose-how-creatures-block",
        ],
    ),
    (
        M::BlockChooserIsTheFirst,
        &["509.1a"],
        &["two-real-players-choose-how-creatures-block-and-the-last-one-does"],
    ),
    (
        M::ForcedBlockCost,
        &["509.1a"],
        &[
            "a-real-block-tax-is-paid-or-refused-by-the-blockers-controller",
            "a-real-block-tax-refused-three-times-ends-the-taxed-blocks",
        ],
    ),
    (
        M::BlockChooserCannotLeave,
        &["104.3a"],
        &["a-real-player-who-was-to-choose-the-blocks-leaves-and-the-defender-chooses"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BlockChooserUnread, "gx-core::control::player_rules"),
    (M::BlockChooserIsTheFirst, "gx-core::control::player_rules"),
    (M::ForcedBlockCost, "gx-core::control::combat::block"),
    (
        M::BlockChooserCannotLeave,
        "gx-core::control::leave::withdraw",
    ),
];
