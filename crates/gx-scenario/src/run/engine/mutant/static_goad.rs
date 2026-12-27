// group: StaticGoad + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::static_goad`: wrong engines of a static "is
//! goaded" and of the question "is it goaded" (CR 701.15b, 701.15d), engine points in
//! `gx-core::control::combat`.

group! {
    StaticGoad;
    /// The goader is the controller of the object the source is attached to, not of
    /// the source (wrong, CR 701.15b).
    StaticGoadAvoidsHostController,
    /// Each static of one player is a goad of its own (wrong, CR 701.15d).
    StaticGoadCountsTwice,
    /// A trigger that asks if a creature is goaded is told yes of any (wrong, CR 701.15b).
    EveryCreatureReadsAsGoaded,
    /// A trigger that asks if a creature is goaded is told no (wrong, CR 701.15b).
    GoadedReadsAsNo,
}

const ENDS: &str = "a-static-goad-ends-when-its-aura-leaves";
const LORD: &str = "a-static-goad-on-every-creature-of-a-type-avoids-its-controller";
const TWICE: &str = "a-static-goad-by-the-same-player-twice-counts-once";

const ATTACK: &str = "a-real-watcher-of-goaded-attackers-hears-only-the-goaded-one";
const DAMAGE: &str = "a-goaded-creature-that-dies-dealing-combat-damage-is-still-heard";
const AURA: &str = "a-creature-an-aura-token-goads-is-heard-dealing-combat-damage";

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::StaticGoadAvoidsHostController, &["701.15b"], &[ENDS, LORD]),
    (M::StaticGoadCountsTwice, &["701.15b"], &[TWICE]),
    (M::EveryCreatureReadsAsGoaded, &["701.15"], &[ATTACK]),
    (M::GoadedReadsAsNo, &["701.15"], &[ATTACK, DAMAGE, AURA]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::StaticGoadAvoidsHostController, "gx-core::control::combat::checks"),
    (M::StaticGoadCountsTwice, "gx-core::control::combat::checks"),
    (M::EveryCreatureReadsAsGoaded, "gx-core::control::combat::checks"),
    (M::GoadedReadsAsNo, "gx-core::control::combat::checks"),
];

pub const POINTS: &[(M, &str)] = &[
    (M::StaticGoadAvoidsHostController, "static-goad-avoids-host-controller"),
    (M::StaticGoadCountsTwice, "static-goad-counts-twice"),
    (M::EveryCreatureReadsAsGoaded, "every-creature-reads-as-goaded"),
    (M::GoadedReadsAsNo, "goaded-reads-as-no"),
];
