// group: EngAgainCompile + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_again_compile`: the wrong compile of
//! an ability that makes another trigger an additional time (CR 603.2d). A
//! variant is a one-line wrong branch in `gx-front` behind `toggle::on("name")`,
//! turned on while the scenario's `oracle` card table is built ([`toggle`]
//! names it).

group! {
    EngAgainCompile;
    /// The event an extra trigger needs is dropped when the card is lowered:
    /// every trigger of the sources doubles, whatever caused it (wrong, CR
    /// 603.2d).
    ExtraTriggerCauseDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ExtraTriggerCauseDropped,
    &["603.2d"],
    &["a-real-creature-doubles-a-dies-trigger-of-a-creature-dying"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ExtraTriggerCauseDropped, "gx-front::lower::again")];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ExtraTriggerCauseDropped => "extra-trigger-cause-dropped",
    }
}
