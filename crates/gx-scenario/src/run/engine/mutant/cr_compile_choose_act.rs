// group: CrCompileChooseAct + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_choose_act`: the wrong compile
//! of "a player chooses `n` permanents they control, then ..." (CR 608.2d,
//! 609.3), a `toggle::on("name")` branch in `gx-compile` ([`toggle`] names it).

group! {
    CrCompileChooseAct;
    /// The ability's controller makes the choice, whoever the text names as
    /// the chooser (wrong, CR 608.2d).
    ChooserIsController,
    /// The choice takes every candidate, not the `n` the text names (wrong,
    /// CR 609.3).
    ChooseActMovesAll,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChooserIsController,
        &["609.1"],
        &["a-real-edict-asks-the-targeted-seat-to-choose-its-own-creature"],
    ),
    (
        M::ChooseActMovesAll,
        &["609.1"],
        &["a-real-two-lands-return-as-one-pick-list-of-two"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChooserIsController, "gx-compile::routine::choose_act"),
    (M::ChooseActMovesAll, "gx-compile::routine::choose_act"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ChooserIsController => "chooser-is-controller",
        M::ChooseActMovesAll => "choose-act-moves-all",
    }
}
