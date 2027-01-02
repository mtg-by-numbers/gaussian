// group: PlayerCant + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::player_cant`: the wrong compiles of "can't gain life" and
//! "can't draw cards" (CR 101.2, 119.7, 121.3), and of an event that can't happen to a permanent
//! (CR 614.17); debug builds only.

group! {
    PlayerCant;
    /// "Your opponents can't gain life" binds its controller too (wrong, CR 102.3).
    PlayerCantHitsEveryPlayer,
    /// "Can't draw cards" lets the draw happen (wrong, CR 101.2, 121.3).
    PlayerCantDrawDropped,
    /// "Can't have +1/+1 counters put on them" stops counters of every kind (wrong, CR 122.1).
    CounterBanAnyKind,
    /// "Can't become untapped" lets it untap (wrong, CR 614.17).
    UntapBanDropped,
    /// "Can't be turned face up", "can't phase in", "can't become suspected" and "can't be sacrificed" let it
    /// happen (wrong, CR 614.17).
    EventBanDropped,
    /// "Your opponents can't gain life this turn" binds the player who made it (wrong, CR 102.3).
    MadeBanForItsMaker,
    /// "Can't gain life for the rest of the game" ends with the turn (wrong, CR 611.2a).
    MadeBanEndsWithTheTurn,
    /// "They can't gain life" of the player it damaged binds every player (wrong, CR 101.2).
    MadeBanForEveryPlayer,
    /// "Your life total can't change" stops the gain alone (wrong, CR 119.8).
    LockedLifeIsLost,
    /// What an effect says can't happen to an object is an ability of that, lost with its others (wrong, CR 613.11).
    BanOfAnEffectIsAnAbility,
}

const DYING: &str = "a-real-dying-creature-stops-the-life-gains-of-the-player-it-damages-for-good";
const AURA: &str = "a-real-aura-says-its-creature-cant-become-untapped-or-get-counters";
const KIND: &str = "a-real-creature-stops-one-kind-of-counter-on-the-creatures-it-names";

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MadeBanForEveryPlayer => "made-ban-for-every-player",
        M::PlayerCantHitsEveryPlayer => "player-cant-hits-every-player",
        M::PlayerCantDrawDropped => "player-cant-draw-dropped",
        M::CounterBanAnyKind => "counter-ban-any-kind",
        M::UntapBanDropped => "untap-ban-dropped",
        M::EventBanDropped => "event-ban-dropped",
        M::MadeBanForItsMaker => "made-ban-for-its-maker",
        M::MadeBanEndsWithTheTurn => "made-ban-ends-with-the-turn",
        M::LockedLifeIsLost => "locked-life-is-lost",
        M::BanOfAnEffectIsAnAbility => "ban-of-an-effect-is-an-ability",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PlayerCantHitsEveryPlayer,
        &["101.2"],
        &["a-real-creature-stops-only-its-opponents-life-gains"],
    ),
    (
        M::PlayerCantDrawDropped,
        &["101.2"],
        &[
            "a-real-creature-stops-every-draw-and-the-draw-step",
            "a-real-enchantment-stops-draws-and-life-gains-at-once",
        ],
    ),
    (
        M::PlayerCantDrawDropped,
        &["121.2b"],
        &["a-real-draw-beyond-the-turns-first-meets-no-replacement"],
    ),
    (
        M::LockedLifeIsLost,
        &["101.2", "119.8"],
        &[
            "a-real-player-whose-life-is-locked-pays-no-life-but-zero",
            "a-real-life-total-that-cant-change-is-set-to-no-other-number",
            "a-real-lock-of-a-life-total-ends-within-a-resolution",
            "a-real-life-total-that-cant-change-is-neither-gained-lost-nor-paid",
            "a-real-player-whose-life-is-locked-has-protection-until-their-next-turn",
        ],
    ),
    (M::CounterBanAnyKind, &["614.17"], &[KIND]),
    (
        M::BanOfAnEffectIsAnAbility,
        &["613.11"],
        &["a-real-effect-untap-ban-is-no-ability-its-target-can-lose"],
    ),
    (
        M::UntapBanDropped,
        &["614.17", "614.17b"],
        &[
            AURA,
            "a-real-effect-untap-ban-blocks-an-untap-cost",
            "a-real-effect-untap-ban-blocks-untap-effects-and-the-untap-step",
            "a-real-effect-untap-ban-stays-when-the-target-changes-control",
            "a-real-effect-untap-ban-of-a-token-copy-outlasts-the-original",
            "a-real-effect-untap-ban-leaves-the-others-of-a-mass-untap",
        ],
    ),
    (
        M::EventBanDropped,
        &["611.3a", "614.17", "614.17b", "702.26a"],
        &[
            "a-real-hound-stops-its-opponents-creatures-turning-up-in-its-controllers-turn",
            "a-real-aura-keeps-a-face-down-creature-face-down-until-it-leaves",
            "a-real-aura-keeps-its-creature-from-being-suspected-until-it-leaves",
            "a-real-token-keeps-every-permanent-phased-out-until-it-dies",
            "a-real-treasure-its-controller-cant-sacrifice-makes-no-mana",
            "a-real-cost-in-artifacts-takes-no-treasure-its-controller-cant-sacrifice",
            "a-real-creature-its-only-opponent-owns-stays-home-and-pays-for-nothing",
        ],
    ),
    (
        M::MadeBanForItsMaker,
        &["101.2"],
        &[
            "a-real-enchantment-stops-its-opponents-life-gains-for-a-turn",
            "a-real-instant-stops-life-gains-and-deals-damage",
            "a-real-spell-keeps-its-caster-in-the-game-for-another-players-turn",
            "a-real-spell-at-five-life-stops-every-loss-of-its-caster-for-the-turn",
        ],
    ),
    (
        M::MadeBanEndsWithTheTurn,
        &["101.2"],
        &[
            "a-real-creature-stops-the-life-gains-of-a-player-it-damaged-for-good",
            DYING,
        ],
    ),
    (
        M::MadeBanForEveryPlayer,
        &["101.2"],
        &[
            "a-real-spell-at-five-life-stops-every-loss-of-its-caster-for-the-turn",
            DYING,
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PlayerCantHitsEveryPlayer, "gx-compile::replace::cant"),
    (M::PlayerCantDrawDropped, "gx-compile::replace::cant"),
    (M::CounterBanAnyKind, "gx-compile::replace::cant"),
    (M::UntapBanDropped, "gx-compile::replace::cant"),
    (M::EventBanDropped, "gx-compile::replace::cant"),
    (M::MadeBanForItsMaker, "gx-compile::routine::made"),
    (M::MadeBanEndsWithTheTurn, "gx-compile::routine::made"),
    (M::LockedLifeIsLost, "gx-compile::replace::cant"),
    (M::MadeBanForEveryPlayer, "gx-compile::routine::made"),
    (M::BanOfAnEffectIsAnAbility, "gx-compile::layout::granted"),
];
