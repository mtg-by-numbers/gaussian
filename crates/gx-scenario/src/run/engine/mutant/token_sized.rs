// group: TokenSized + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::token_sized`: the wrong compile of "an X/X token, where X
//! is a count" (CR 111.3, 208.2, 608.2h), a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    TokenSized;
    /// The number the token's size is set to is never read: every such token is a 1/1.
    SizedNumberLost,
}

const STEM: &str = "a-real-wrath-then-token-sized-by-the-creatures-destroyed";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(M::SizedNumberLost, &["608.2h"], &[STEM])];

pub const HOMES: &[(M, &str)] = &[(M::SizedNumberLost, "gx-compile::routine::tokens")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SizedNumberLost => "token-sized-number-lost",
    }
}
