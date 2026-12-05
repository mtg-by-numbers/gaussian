//! `gx-scenario::run::engine::mutant::eng_act_b`: engine points for keyword
//! actions (CR 701.27b). A variant is a one-line wrong branch in the engine
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only. To add one: a variant, a `POINTS` row, a
//! `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngActB;
    /// The "turned face up" trigger bucket also listens for a face change, so
    /// a transform wakes a watcher of permanents turned face up (CR 701.27b).
    FaceUpHearsSetFace,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::FaceUpHearsSetFace, "face-up-hears-set-face")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::FaceUpHearsSetFace,
    &["701.27b"],
    &["a-turned-face-up-watcher-ignores-a-transform"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::FaceUpHearsSetFace, "gx-view::trig_index")];
