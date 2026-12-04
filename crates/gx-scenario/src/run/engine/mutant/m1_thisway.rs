//! `gx-scenario::run::engine::mutant::m1_thisway`: the wrong engines of the
//! CHUNK-m1thisway lane (CR 700.5, 608.2c, 119.3), each a wrong reading of the
//! one routine of `devotion-drain-gains-what-was-lost`:
//!
//! - `DevotionCountsEveryColour`: `GET`'s mana symbols property reads the mask
//!   as every colour, so a symbol of another colour counts toward devotion
//!   (CR 700.5).
//! - `PerformedReadsPlanned`: "the life lost this way" is the planned amount
//!   (the devotion of each of three opponents) instead of the difference the
//!   life totals show (CR 608.2c, 119.3).
//! - `DrawReadsPlanned`: "a card for each card drawn this way" is the planned
//!   draws (one per opponent) instead of the cards that arrived (CR 121.1,
//!   121.4, 608.2c).

use super::hooks::Hooks;

group! {
    M1Thisway;
    /// Devotion to black counts the symbols of every colour (CR 700.5).
    DevotionCountsEveryColour,
    /// The life lost this way is the planned amount, not the difference
    /// (CR 608.2c, 119.3).
    PerformedReadsPlanned,
    /// The cards drawn this way are the planned draws, not the cards that
    /// arrived (CR 121.4, 608.2c).
    DrawReadsPlanned,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DevotionCountsEveryColour,
        &["700.5"],
        &["devotion-drain-gains-what-was-lost"],
    ),
    (
        M::PerformedReadsPlanned,
        &["608.2c", "119.3"],
        &["devotion-drain-gains-what-was-lost"],
    ),
    (
        M::DrawReadsPlanned,
        &["121.1", "608.2c"],
        &["a-draw-for-each-card-drawn-this-way"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): both rewrite a routine's text, so no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {
    /// [`M::DevotionCountsEveryColour`]: the devotion read's mask (black, 4)
    /// becomes all five colours (31), `4 << 8 | 13` to `31 << 8 | 13`.
    /// [`M::PerformedReadsPlanned`]: the clamp that closes the life difference
    /// becomes the devotion times the three opponents. [`M::DrawReadsPlanned`]:
    /// the clamp that closes the hand difference becomes the three draws
    /// planned.
    fn text(self, t: &str) -> Option<String> {
        match self {
            M::DevotionCountsEveryColour => Some(t.replace("#1037", "#7949")),
            M::PerformedReadsPlanned => Some(t.replace(
                "MAX r0, r0, #0; GAIN_LIFE",
                "MUL r0, r3, #3; GAIN_LIFE",
            )),
            M::DrawReadsPlanned => Some(t.replace(
                "MAX r0, r0, #0; DRAW ctx.controller",
                "LOAD r0, #3; DRAW ctx.controller",
            )),
        }
    }
}
