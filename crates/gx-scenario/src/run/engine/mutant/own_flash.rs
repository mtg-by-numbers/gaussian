// group: OwnFlash + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::own_flash`: the wrong compile (`toggle::on`, [`toggle`]) and the engine points
//! ([`POINTS`]) for a spell that its own permission let be cast as though it had flash, and that is sacrificed for it at the
//! next cleanup step (CR 601.3, 307.5a, 603.7), and for "the next cleanup step" itself.

group! {
    OwnFlash;
    /// The permission compiles as one that asks nothing in return (wrong, CR 603.7a).
    OwnFlashIsFree,
    /// A spell cast when a sorcery could be is marked too (wrong, CR 307.5a).
    OwnFlashMarksEveryCast,
    /// The card's own permission is used though another lets the spell be cast (wrong, CR 601.3).
    OwnFlashBeforeAnother,
    /// The permanent is sacrificed at the next end step (wrong, CR 514.3a, 603.7b).
    OwnFlashSacAtTheEndStep,
    /// Only the player who cast the spell sacrifices the permanent (wrong, CR 701.21a).
    OwnFlashSacByTheCaster,
    /// A copy of the spell counts as cast by its own permission (wrong, CR 707.10).
    CopyWasCastByOwnFlash,
    /// "At the beginning of the next cleanup step" compiles as the next end step (wrong, CR 514.3a, 513.1).
    CleanupStepIsTheEndStep,
    /// A spell that a resolving effect has a player cast needs its own permission for the time of it (wrong, CR 608.2g).
    ResolvingCastUsesOwnFlash,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OwnFlashMarksEveryCast, "own-flash-marks-every-cast"),
    (M::OwnFlashBeforeAnother, "own-flash-before-another-permission"),
    (M::OwnFlashSacAtTheEndStep, "own-flash-sac-at-the-end-step"),
    (M::OwnFlashSacByTheCaster, "own-flash-sac-by-the-caster"),
    (M::CopyWasCastByOwnFlash, "copy-was-cast-by-own-flash"),
    (M::ResolvingCastUsesOwnFlash, "resolving-cast-uses-own-flash"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const CLEANUP: &str =
    "a-real-enchantment-cast-by-its-own-flash-is-sacrificed-as-the-cleanup-step-begins";
const NOT_OWN: &str =
    "a-real-enchantment-cast-at-the-time-of-a-sorcery-or-by-another-flash-is-not-sacrificed";
const IN_CLEANUP: &str =
    "a-real-enchantment-cast-by-its-own-flash-in-a-cleanup-step-is-sacrificed-in-the-one-after-it";
const STOLEN: &str =
    "a-real-enchantment-cast-by-its-own-flash-is-sacrificed-by-the-player-who-stole-it";
const COPIED: &str = "a-real-copy-of-an-enchantment-cast-by-its-own-flash-is-not-sacrificed";
const ENDED: &str =
    "a-real-enchantment-cast-by-its-own-flash-is-sacrificed-though-the-turn-is-ended";
const AURA: &str = "a-real-aura-cast-by-its-own-flash-holds-until-the-cleanup-step";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OwnFlashIsFree,
        &["514.3a", "725.1d", "707.10"],
        &[CLEANUP, IN_CLEANUP, COPIED, ENDED, AURA],
    ),
    (M::OwnFlashMarksEveryCast, &["307.5a"], &[NOT_OWN]),
    (M::OwnFlashBeforeAnother, &["307.5a"], &[NOT_OWN]),
    (
        M::OwnFlashSacAtTheEndStep,
        &["514.3a", "725.1d"],
        &[CLEANUP, IN_CLEANUP, ENDED],
    ),
    (M::OwnFlashSacByTheCaster, &["701.21a"], &[STOLEN]),
    (M::CopyWasCastByOwnFlash, &["707.10"], &[COPIED]),
    (
        M::ResolvingCastUsesOwnFlash,
        &["608.2g", "702.94a"],
        &[
            "a-real-card-that-has-flash-for-more-mana-is-cast-from-exile-in-a-resolution-without-it",
            "a-real-enchantment-cast-for-a-miracle-in-another-players-turn-is-not-sacrificed",
            "a-real-card-that-has-flash-for-more-mana-is-cast-for-a-miracle-without-it",
        ],
    ),
    (
        M::CleanupStepIsTheEndStep,
        &["514.3a"],
        &[
            "a-real-land-goes-back-to-the-hand-in-the-cleanup-step-after-its-owner-discarded",
            "a-real-aura-is-sacrificed-in-the-cleanup-step-after-its-creature-attacked",
            "three-real-tokens-are-exiled-in-the-cleanup-step-and-ones-made-in-it-in-the-next",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OwnFlashIsFree, "gx-front::lower::casting::when"),
    (M::OwnFlashMarksEveryCast, "gx-core::control::cast::flash_for"),
    (M::OwnFlashBeforeAnother, "gx-core::control::cast::flash_for"),
    (M::OwnFlashSacAtTheEndStep, "gx-core::control::cast::origin::rider"),
    (M::OwnFlashSacByTheCaster, "gx-core::trigger::inherent"),
    (M::CopyWasCastByOwnFlash, "gx-state::facts"),
    (M::ResolvingCastUsesOwnFlash, "gx-core::control::cast::begin"),
    (M::CleanupStepIsTheEndStep, "gx-front::lower::ability::event"),
];

/// The wrong-compile toggle a variant turns on while the oracle card table is
/// built (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::OwnFlashIsFree => Some("flash-until-cleanup-is-flash"),
        M::CleanupStepIsTheEndStep => Some("cleanup-step-is-the-end-step"),
        _ => None,
    }
}
