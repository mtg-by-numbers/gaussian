// group: CompileSecret + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::compile_secret`: a wrong reading of the numbers chosen secretly (CR 101.4), a
//! `toggle::on("name")` branch in `gx_compile::routine::secret` ([`toggle`]).

group! {
    CompileSecret;
    /// The highest number is read as the lowest (wrong, CR 101.4).
    HighestIsTheLowest,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::HighestIsTheLowest,
    &["101.4"],
    &[
        "a-real-secret-number-deals-the-highest-to-all-who-chose-it-and-spares-the-lowest-hand",
        "a-copy-of-a-real-spell-asks-for-secret-numbers-of-its-own",
    ],
)];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[(M::HighestIsTheLowest, "gx-compile::routine::secret")];

/// The toggle name a wrong lowering turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::HighestIsTheLowest => "secret-highest-is-the-lowest",
    }
}
