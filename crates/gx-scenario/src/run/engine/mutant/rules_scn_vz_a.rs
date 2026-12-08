// group: RulesScnVzA + SCOPED
//! `gx-scenario::run::engine::mutant::rules_scn_vz_a`: the wrong engines of
//! the game-concepts rules chunk (CR 106.3 mana an effect adds, CR 122.5 a
//! counter move that cannot be completed). Each rewrites one statement of a
//! routine as the scenario card table compiles it, the way `gx-core::exec`
//! would run it wrongly. A fixture, never a game.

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
}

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
        }
    }
}
