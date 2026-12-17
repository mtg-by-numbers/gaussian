// group: RulesScnVzA + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_vz_a`: the wrong engines of
//! the game-concepts rules chunk (CR 106.3 mana an effect adds, CR 122.5 a
//! counter move that cannot be completed). Each rewrites one statement of a
//! routine as the scenario card table compiles it, or flips one engine point
//! behind `gx_state::mutant::on("name")`, the way `gx-core::exec` would run it
//! wrongly. A fixture, never a game.

use super::hooks::Hooks;

group! {
    RulesScnVzA;
    /// Mana an effect tells a named player to add goes to the effect's
    /// controller instead (CR 106.3 broken: "instructs a player to add").
    EffectManaToController,
    /// A move of counters removes them from the first object even when they
    /// cannot be put onto the second (CR 122.5 broken: "no counter is
    /// removed from or put onto anything").
    MoveRemovesWithoutPutting,
    /// `MOVE_COUNTERS` ignores the destination object's zone and puts counters
    /// on a non-battlefield card (CR 122.5 broken).
    MoveCountersIgnoresDestZone,
    /// `CHOOSE_MAY` guarding `MOVE_COUNTERS` poses a choice even when the move
    /// is impossible (CR 122.5, 608.2d, 702.58a broken).
    MayMoveCountersAlwaysAsks,
    /// `CHOOSE_MAY` guarding one `FIGHT_EACH` body poses a choice even when
    /// no fight can happen (CR 608.2d, 701.14b broken).
    MayFightAlwaysAsks,
    /// `CHOOSE_MAY` guarding `HIDDEN` of a land poses a choice even when its
    /// controller can play no land (CR 305.2a, 305.2b, 608.2d broken).
    MayHiddenLandAlwaysAsks,
    /// `CHOOSE_MAY` guarding `HIDDEN` asks yes or no instead of one pick list
    /// of the hidden card with `DONE` (CR 608.2d, 702.75a broken).
    HideawayMayAsksYesNo,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::MoveCountersIgnoresDestZone,
        "move-counters-ignores-dest-zone",
    ),
    (M::MayMoveCountersAlwaysAsks, "may-move-counters-always-asks"),
    (M::MayFightAlwaysAsks, "may-fight-always-asks"),
    (M::MayHiddenLandAlwaysAsks, "may-hidden-land-always-asks"),
    (M::HideawayMayAsksYesNo, "hideaway-may-asks-yes-no"),
];

/// No mutation here is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill
/// on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EffectManaToController,
        &["106.3"],
        &[
            "an-effect-adds-mana-to-the-player-it-names",
            "a-targeted-ability-adds-its-mana-as-it-resolves",
        ],
    ),
    (
        M::MoveRemovesWithoutPutting,
        &["122.5"],
        &["a-move-onto-a-departed-object-moves-nothing"],
    ),
    (
        M::MoveCountersIgnoresDestZone,
        &["122.5"],
        &["a-move-onto-a-graveyard-card-moves-nothing"],
    ),
    (
        M::MayMoveCountersAlwaysAsks,
        &["702.58a"],
        &["a-real-graft-trigger-skips-the-choice-when-donor-or-receiver-leaves"],
    ),
    (
        M::MayFightAlwaysAsks,
        &["115.6"],
        &["a-may-fight-asks-nothing-when-no-fight-can-happen"],
    ),
    (
        M::MayHiddenLandAlwaysAsks,
        &["305.2a"],
        &["a-real-hideaway-land-is-not-offered-when-no-land-play-is-left"],
    ),
    (
        M::HideawayMayAsksYesNo,
        &["608.2d"],
        &[
            "a-real-hidden-card-yes-casts-it-and-returns-the-vehicle-to-hand",
            "a-real-hidden-card-no-leaves-the-vehicle-on-the-battlefield",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MoveCountersIgnoresDestZone, "gx-core::exec::counters"),
    (M::MayMoveCountersAlwaysAsks, "gx-core::exec::counters"),
    (M::MayFightAlwaysAsks, "gx-core::exec::damage::fight"),
    (M::MayHiddenLandAlwaysAsks, "gx-core::exec::hideaway"),
    (M::HideawayMayAsksYesNo, "gx-core::exec::hideaway"),
];

impl Hooks for M {
    /// [`M::EffectManaToController`]: an `ADD_MANA` naming the target in
    /// `r0` adds to `ctx.controller`. [`M::MoveRemovesWithoutPutting`]: a
    /// `MOVE_COUNTERS` of +1/+1 counters becomes a removal of up to three
    /// from the first object and a placement of three on the second, each
    /// done on its own.
    fn text(self, t: &str) -> Option<String> {
        match self {
            M::EffectManaToController => {
                Some(t.replace("ADD_MANA r0, ", "ADD_MANA ctx.controller, "))
            }
            M::MoveRemovesWithoutPutting => Some(t.replace(
                "MOVE_COUNTERS r0, r1, #1",
                "REMOVE_COUNTERS r0, #1, #3; ADD_COUNTERS r1, #1, #3",
            )),
            M::MoveCountersIgnoresDestZone
            | M::MayMoveCountersAlwaysAsks
            | M::MayFightAlwaysAsks
            | M::MayHiddenLandAlwaysAsks
            | M::HideawayMayAsksYesNo => None,
        }
    }
}
