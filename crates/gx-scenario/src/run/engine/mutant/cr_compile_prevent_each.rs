// group: CrCompilePreventEach + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_prevent_each`: the wrong lowering of a
//! prevention over each of an untargeted set (CR 615.11), a branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompilePreventEach;
    /// A "next damage to each creature you control" shield lowers over every permanent, so
    /// a creature the controller does not control is shielded too (wrong, CR 615.11).
    PreventEachDropsFilter,
}

const EACH: &str = "a-real-prevention-over-each-creature-you-control-shields-every-one-of-them";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(M::PreventEachDropsFilter, &["615.11"], &[EACH])];

pub const HOMES: &[(M, &str)] = &[(
    M::PreventEachDropsFilter,
    "gx-front::lower::lanes::prevent_next",
)];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PreventEachDropsFilter => "prevent-each-drops-filter",
    }
}
