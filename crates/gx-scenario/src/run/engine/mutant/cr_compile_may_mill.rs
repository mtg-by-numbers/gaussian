// group: CrCompileMayMill + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_may_mill`: the wrong compile of an optional
//! mill (CR 701.17b, 608.2d), a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileMayMill;
    /// An optional mill of N cards is asked even when the library holds fewer than N, so the
    /// player is offered an action they can't choose (wrong, CR 701.17b, 608.2d).
    MayMillAskedShort,
}

const NOT_ASKED: &str = "an-optional-mill-the-library-cannot-meet-is-not-asked";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(M::MayMillAskedShort, &["608.2d"], &[NOT_ASKED])];

pub const HOMES: &[(M, &str)] = &[(M::MayMillAskedShort, "gx-compile::routine::flow")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MayMillAskedShort => "may-mill-asked-short",
    }
}
