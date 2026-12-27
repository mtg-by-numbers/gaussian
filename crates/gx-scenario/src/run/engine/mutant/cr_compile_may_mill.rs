// group: CrCompileMayMill + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_may_mill`: the wrong compile of an optional
//! action that can't be done (CR 608.2d), a mill (CR 701.17b), a destruction (CR 702.12b) or the
//! put of a card a search did not find, a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileMayMill;
    /// An optional mill of N cards is asked even when the library holds fewer than N, so the
    /// player is offered an action they can't choose (wrong, CR 701.17b, 608.2d).
    MayMillAskedShort,
    /// "You may destroy it. If you do, ..." is asked about a permanent with indestructible, and
    /// a yes counts as done (wrong, CR 608.2d, 702.12b).
    DestroyIndestructibleAsks,
    /// "You may put that card onto the battlefield" is asked when the search found no card
    /// (wrong, CR 608.2d).
    MayPutNothingAsks,
}

const NOT_ASKED: &str = "an-optional-mill-the-library-cannot-meet-is-not-asked";
const DESTROY: &str = "a-real-optional-destruction-is-not-asked-about-an-indestructible-artifact";
const PUT: &str = "a-real-optional-put-is-not-asked-when-the-search-found-nothing";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MayMillAskedShort, &["608.2d"], &[NOT_ASKED]),
    (M::DestroyIndestructibleAsks, &["608.2d"], &[DESTROY]),
    (M::MayPutNothingAsks, &["608.2d"], &[PUT]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::MayMillAskedShort, "gx-compile::routine::flow"),
    (M::DestroyIndestructibleAsks, "gx-compile::routine::flow"),
    (M::MayPutNothingAsks, "gx-compile::routine::flow"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::MayMillAskedShort => "may-mill-asked-short",
        M::DestroyIndestructibleAsks => "may-destroy-indestructible-asks",
        M::MayPutNothingAsks => "may-put-nothing-asks",
    }
}
