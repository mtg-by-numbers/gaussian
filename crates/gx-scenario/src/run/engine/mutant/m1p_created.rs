//! `gx-scenario::run::engine::mutant::m1p_created`: the wrong engines of the
//! M1P-7 lane. Seam stub (M1P-0a): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1pCreated;
    /// The cleanup does not end a body shield row a spell created: the
    /// replacement it made outlives the turn (CR 514.2).
    CreatedRowOutlivesTurn,
    /// A created shield that names the object it recorded (damage "target
    /// creature would deal") prevents the damage of every source (CR 615.1,
    /// 611.2c).
    CreatedShieldAnySource,
    /// A body shield row with definition index > 0 is dropped, so a second
    /// shield created by the same routine never takes effect (CR 615.1, 615.3).
    BodyShieldIndexIgnored,
    /// A replacement made until its player's next turn ends with the turn it was made in (CR 611.2a).
    MadeRowEndsWithTurn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CreatedRowOutlivesTurn, "created-row-outlives-turn"),
    (M::CreatedShieldAnySource, "created-shield-any-source"),
    (M::BodyShieldIndexIgnored, "body-shield-index-ignored"),
    (M::MadeRowEndsWithTurn, "made-row-ends-with-turn"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CreatedRowOutlivesTurn,
        &["514.2"],
        &["would-die-this-turn-exile-instead"],
    ),
    (
        M::CreatedShieldAnySource,
        &["615.1"],
        &["a-shield-prevents-the-damage-of-its-target"],
    ),
    (
        M::BodyShieldIndexIgnored,
        &["615.1"],
        &["a-real-activated-ability-prevents-combat-damage-to-and-by-target-creature"],
    ),
    (
        M::MadeRowEndsWithTurn,
        &["615.1", "800.4m", "500.7"],
        &[
            "a-real-planeswalker-prevents-the-damage-of-a-permanent-until-its-next-turn",
            "a-real-until-next-turn-prevention-lasts-until-its-departed-player-would-have-begun",
            "a-real-until-next-turn-prevention-ends-with-an-extra-turn-of-its-player",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::CreatedRowOutlivesTurn,
        "gx-core::control::leave::shields::shield_ends",
    ),
    (M::CreatedShieldAnySource, "gx-core::replace::source_ok"),
    (M::BodyShieldIndexIgnored, "gx-core::exec::effect::shield_step"),
    (M::MadeRowEndsWithTurn, "gx-core::exec::effect::shield_step"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
