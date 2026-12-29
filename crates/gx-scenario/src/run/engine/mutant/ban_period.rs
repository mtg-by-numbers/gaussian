// group: BanPeriod + HOMES + SCOPED + POINTS
//! Engine points and wrong lowerings: what an effect keeps players and their creatures from doing for a
//! time (CR 101.2, 611.2a, 508.1c, 602.5), docs/hld/16-scenarios.md, "Engine points". Debug builds only.

group! {
    BanPeriod;
    /// A rule about objects that an effect gives a player ("can't activate abilities") is not read (CR 602.5).
    GivenActivationBanUnread,
    /// The creatures that can't attack are those of the player who made the effect (CR 508.1c).
    AttackBanOnItsMaker,
    /// Of two bans one instruction makes, the first alone is there (CR 101.2).
    SecondBanDropped,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::GivenActivationBanUnread,
        "activation-ban-of-an-effect-unread",
    ),
    (M::AttackBanOnItsMaker, "attack-ban-on-its-maker"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const HUSH: &str =
    "a-real-spell-keeps-one-player-from-instants-sorceries-and-abilities-for-a-turn";
const QUIET: &str = "a-real-spell-keeps-opponents-from-spells-and-loyalty-abilities-for-a-turn";
const PRIEST: &str = "a-real-ability-keeps-a-players-creatures-from-attacking-for-a-turn";
const GUARD: &str =
    "a-real-guard-keeps-an-opponent-who-does-not-pay-from-attacking-its-controller";
const SPELL: &str = "a-real-spell-keeps-every-creature-from-attacking-its-caster-until-their-turn";
const WEB: &str = "a-real-enchantment-keeps-an-opponent-who-exiles-no-card-from-attacking";

/// Claim-scoped: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::GivenActivationBanUnread, &["101.2"], &[HUSH, QUIET]),
    (M::AttackBanOnItsMaker, &["101.2"], &[GUARD, WEB, SPELL]),
    (M::SecondBanDropped, &["101.2"], &[HUSH, QUIET, PRIEST]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::GivenActivationBanUnread,
        "gx-core::control::player_rules",
    ),
    (
        M::AttackBanOnItsMaker,
        "gx-core::control::combat::checks::effect_block",
    ),
    (M::SecondBanDropped, "gx-front::lower::player_rule::turn"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is built.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::GivenActivationBanUnread | M::AttackBanOnItsMaker => None,
        M::SecondBanDropped => Some("ban-of-two-keeps-the-first"),
    }
}
