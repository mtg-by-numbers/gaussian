// group: CrCompileChooseObjs + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_choose_objs`: the wrong compile
//! of "a player chooses any number of permanents, moves them, then reads how many
//! moved" (CR 608.2c, 609.1), a `toggle::on("name")` branch in `gx-compile`
//! ([`toggle`] names it). The wrong return of an exile "until this leaves" is the
//! group `cr2_delayed`'s `UntilNamedMissing`, whose toggle the chosen exile obeys.

group! {
    CrCompileChooseObjs;
    /// The moved set is emptied once the chosen permanents moved, so a later
    /// read of how many moved counts none (wrong, CR 608.2c).
    ChosenMoveCountDropped,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ChosenMoveCountDropped,
    &["609.1"],
    &["a-real-return-any-number-pumps-by-the-number-returned"],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ChosenMoveCountDropped, "gx-compile::routine::chosen")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ChosenMoveCountDropped => "chosen-move-count-dropped",
    }
}
