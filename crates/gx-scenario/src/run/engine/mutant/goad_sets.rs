// group: GoadSets + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::goad_sets`: wrong engines of a goad over a
//! set and of "those creatures" after it (CR 701.15, 608.2c, 611.2c): one engine
//! point (`POINTS`) and two wrong lowerings behind `toggle::on("name")`.

group! {
    GoadSets;
    /// A goad is read only off a record of one object, so a creature goaded as
    /// one of a set may attack its goader (wrong, CR 701.15b).
    SetGoadForgetsTheGoader,
    /// The goad of a set is a live one: a creature that enters later is goaded
    /// too (wrong, CR 611.2c).
    SetGoadHoldsLaterCreatures,
    /// The effect on "those creatures" is read live: a creature that enters later
    /// is in it (wrong, CR 608.2c, 611.2c).
    ThoseCreaturesReadLive,
    /// A multi-target goad binds only its first chosen target (wrong, CR 701.15a).
    GoadTargetsOnlyFirst,
}

const SET: &str = "a-real-goad-of-a-set-binds-only-the-creatures-then-there";
const PLAYER: &str = "a-real-goad-by-target-player-binds-only-that-players-creatures";
const THOSE: &str = "those-creatures-after-a-goad-are-the-goaded-set-not-a-live-one";
const LIVE: &str = "creatures-told-to-attack-another-player-avoid-the-effects-controller";
const MULTI: &str = "a-real-goad-of-multiple-targets-binds-each-chosen-creature";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SetGoadForgetsTheGoader,
        &["701.15b", "508.1d"],
        &[SET, PLAYER, LIVE],
    ),
    (M::SetGoadHoldsLaterCreatures, &["701.15a"], &[SET]),
    (M::ThoseCreaturesReadLive, &["701.15a"], &[THOSE]),
    (M::GoadTargetsOnlyFirst, &["701.15a"], &[MULTI]),
];

pub const HOMES: &[(M, &str)] = &[
    (
        M::SetGoadForgetsTheGoader,
        "gx-core::control::combat::require",
    ),
    (
        M::SetGoadHoldsLaterCreatures,
        "gx-front::lower::lanes::goad",
    ),
    (
        M::ThoseCreaturesReadLive,
        "gx-front::lower::lanes::sb_affected",
    ),
    (M::GoadTargetsOnlyFirst, "gx-front::lower::lanes::goad"),
];

/// The `gx_state::mutant::on` name the engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::SetGoadForgetsTheGoader, "set-goad-forgets-the-goader")];

/// The `gx_front::toggle` name a wrong lowering turns on (`None`: the point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SetGoadForgetsTheGoader => None,
        M::SetGoadHoldsLaterCreatures => Some("set-goad-holds-later-creatures"),
        M::ThoseCreaturesReadLive => Some("those-creatures-read-live"),
        M::GoadTargetsOnlyFirst => Some("goad-targets-only-first"),
    }
}
