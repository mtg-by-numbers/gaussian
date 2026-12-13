// group: StaticGoad + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::static_goad`: wrong engines of a static "is
//! goaded" (CR 701.15b, 701.15d), two engine points in `gx-core::control::combat`.

group! {
    StaticGoad;
    /// The goader is the controller of the object the source is attached to, not of
    /// the source (wrong, CR 701.15b).
    StaticGoadAvoidsHostController,
    /// Each static of one player is a goad of its own (wrong, CR 701.15d).
    StaticGoadCountsTwice,
}

const ENDS: &str = "a-static-goad-ends-when-its-aura-leaves";
const LORD: &str = "a-static-goad-on-every-creature-of-a-type-avoids-its-controller";
const TWICE: &str = "a-static-goad-by-the-same-player-twice-counts-once";

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::StaticGoadAvoidsHostController, &["701.15b"], &[ENDS, LORD]),
    (M::StaticGoadCountsTwice, &["701.15b"], &[TWICE]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::StaticGoadAvoidsHostController, "gx-core::control::combat::checks"),
    (M::StaticGoadCountsTwice, "gx-core::control::combat::require"),
];

pub const POINTS: &[(M, &str)] = &[
    (M::StaticGoadAvoidsHostController, "static-goad-avoids-host-controller"),
    (M::StaticGoadCountsTwice, "static-goad-counts-twice"),
];
