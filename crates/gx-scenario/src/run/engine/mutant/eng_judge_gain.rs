// group: EngJudgeGain + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_gain`: the engine points for the life
//! that the damage of a mana ability can give its player while a cost is paid (CR
//! 120.3b, 120.3f, 601.2g; #7167). Compiled in a debug build only.

group! {
    EngJudgeGain;
    /// What a mana ability does besides its mana can only hurt, so a payment that needs the
    /// life it gives is called impossible (wrong, CR 120.3f).
    JudgeOwnGainUnread,
    /// Only an effect on the damage or on the gain can leave its player with more life: damage
    /// that takes none is not thought of (wrong, CR 120.3b, 120.3f).
    JudgeGainWithoutAnEffectUnread,
    /// Every effect on damage, a loss or a gain of life could give its player some, one that
    /// prevents the damage too (wrong, CR 615.1a).
    JudgeAnyEffectGivesLife,
    /// More life could always help, also where no way to pay with it is known (wrong, CR 508.1i,
    /// 601.2g).
    MoreLifeAlwaysHelps,
    /// An attack's cost is counted with the life there is now (wrong, CR 508.1i).
    AttackCostGainUncounted,
    /// How much life comes is not asked: any amount could (wrong, CR 119.4).
    JudgeGainIsAnyAmount,
    /// Only one mana ability gives life, however many there are (wrong, CR 508.1i, 601.2g).
    JudgeGainComesOnce,
    /// The life that an ability costs has not to be there before it gives some (wrong, CR 119.4).
    JudgeGainPaysItsOwnCost,
    /// What gives life now is taken to do so after every tap and at any life (wrong, CR 611.3a).
    JudgeGainIsTakenToLast,
    /// An effect that makes a payment of life cost more is not thought of (wrong, CR 118.3b, 119.4).
    JudgeGainPaysCostsAsNamed,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::JudgeOwnGainUnread, "judge-own-gain-unread"),
    (M::JudgeGainWithoutAnEffectUnread, "judge-gain-without-an-effect-unread"),
    (M::JudgeAnyEffectGivesLife, "judge-any-effect-gives-life"),
    (M::MoreLifeAlwaysHelps, "more-life-always-helps"),
    (M::AttackCostGainUncounted, "attack-cost-gain-uncounted"),
    (M::JudgeGainIsAnyAmount, "judge-gain-is-any-amount"),
    (M::JudgeGainComesOnce, "judge-gain-comes-once"),
    (M::JudgeGainPaysItsOwnCost, "judge-gain-pays-its-own-cost"),
    (M::JudgeGainIsTakenToLast, "judge-gain-is-taken-to-last"),
    (M::JudgeGainPaysCostsAsNamed, "judge-gain-pays-costs-as-named"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const INFECT: &str =
    "a-colour-stays-listed-while-the-damage-of-a-mana-ability-can-give-the-life-another-costs";
const CREATURE: &str =
    "a-colour-stays-listed-while-lifelink-damage-to-a-creature-can-give-the-life-another-source-costs";
const RAISED: &str =
    "a-colour-stays-listed-while-lifelink-and-a-raised-gain-can-give-the-life-another-source-costs";
const REDIRECT: &str =
    "a-colour-stays-listed-while-redirected-lifelink-damage-can-give-the-life-another-source-costs";
const PREVENTED: &str =
    "a-colour-stays-listed-while-a-prevention-can-give-the-life-another-source-costs";

/// The attacks whose cost needs the life that comes.
const ATTACKS: &[&str] = &[
    "an-attack-is-offered-when-lifelink-and-a-raised-gain-give-the-life-its-mana-costs",
    "an-attack-is-paid-with-all-of-the-life-that-a-mana-ability-gives",
    "an-attack-is-paid-with-the-life-that-two-mana-abilities-give",
    "an-attack-is-paid-with-the-life-that-lifelink-and-a-raised-gain-give",
    "an-attack-is-paid-with-the-life-that-lifelink-with-infect-gives",
    "an-attack-is-paid-with-the-life-that-lifelink-damage-to-a-creature-gives",
    "an-attack-is-paid-with-the-life-that-redirected-lifelink-damage-gives",
    "an-attack-is-paid-with-the-life-that-a-prevention-gives",
    "an-attack-is-paid-with-the-life-of-a-source-that-could-be-sacrificed-too",
    "an-attack-with-vigilance-is-paid-with-the-life-that-lifelink-gives",
    "an-attack-is-paid-when-only-an-opponent-loses-more-life",
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::JudgeOwnGainUnread, &["508.1i"], ATTACKS),
    (M::AttackCostGainUncounted, &["508.1i"], ATTACKS),
    (
        M::JudgeGainIsAnyAmount,
        &["119.4"],
        &[
            "an-attack-stays-hidden-when-the-life-that-a-mana-ability-gives-is-one-too-few",
            "a-colour-is-not-listed-when-the-life-that-a-mana-ability-gives-is-too-little",
        ],
    ),
    (
        M::JudgeGainComesOnce,
        &["508.1i"],
        &["an-attack-is-paid-with-the-life-that-two-mana-abilities-give"],
    ),
    (
        M::JudgeGainPaysItsOwnCost,
        &["119.4"],
        &["an-attack-stays-hidden-when-the-ability-that-gives-life-costs-more-than-there-is"],
    ),
    (
        M::JudgeAnyEffectGivesLife,
        &["508.1i"],
        &["an-attack-stays-hidden-when-no-effect-on-the-damage-or-the-gain-gives-life"],
    ),
    (M::JudgeOwnGainUnread, &["601.2g"], &[INFECT, CREATURE, RAISED, REDIRECT, PREVENTED]),
    (M::JudgeGainWithoutAnEffectUnread, &["120.3f"], &[INFECT, CREATURE]),
    (
        M::JudgeAnyEffectGivesLife,
        &["601.2g"],
        &["a-colour-is-not-listed-when-no-effect-on-the-damage-or-the-gain-gives-life"],
    ),
    (
        M::MoreLifeAlwaysHelps,
        &["601.2g"],
        &[
            "a-colour-is-not-listed-when-a-mana-ability-can-give-life-that-no-other-costs",
            "a-colour-is-not-listed-when-only-its-own-source-could-pay-for-the-life",
        ],
    ),
    (
        M::MoreLifeAlwaysHelps,
        &["508.1i"],
        &[
            "an-attack-stays-hidden-when-only-its-own-source-could-pay-for-the-life",
            "an-attack-stays-hidden-when-the-ability-that-costs-life-costs-a-permanent-too",
        ],
    ),
    (
        M::JudgeGainIsTakenToLast,
        &["611.3a"],
        &[
            "an-attack-stays-hidden-when-lifelink-ends-as-its-source-is-tapped",
            "an-attack-stays-hidden-when-lifelink-ends-at-the-life-it-gives",
        ],
    ),
    (
        M::JudgeGainPaysCostsAsNamed,
        &["119.4"],
        &["an-attack-stays-hidden-when-an-effect-raises-the-life-it-costs"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::JudgeOwnGainUnread, "gx-core::control::activate::question"),
    (M::JudgeGainWithoutAnEffectUnread, "gx-core::control::activate::question"),
    (M::JudgeAnyEffectGivesLife, "gx-core::control::activate::question"),
    (M::JudgeGainIsAnyAmount, "gx-core::control::activate::question"),
    (M::MoreLifeAlwaysHelps, "gx-core::control::question::gain"),
    (M::JudgeGainComesOnce, "gx-core::control::question::gain"),
    (M::JudgeGainPaysItsOwnCost, "gx-core::control::question::gain"),
    (M::JudgeGainIsTakenToLast, "gx-core::control::activate::question::comes"),
    (M::JudgeGainPaysCostsAsNamed, "gx-core::control::activate::question::comes"),
    (M::AttackCostGainUncounted, "gx-core::control::combat::afford"),
];
