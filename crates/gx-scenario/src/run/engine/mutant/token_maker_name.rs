// group: TokenMakerName + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::token_maker_name`: the wrong lowering of a card name in an
//! ability of a token (CR 111.3, 201.2), behind `gx_front::toggle::on("name")`.

group! {
    TokenMakerName;
    /// The name of the card that makes the token is read as the token's own (wrong, CR 111.3).
    TokenAbilityKeepsItsMakersName,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TokenAbilityKeepsItsMakersName,
    &["111.3"],
    &[
        "a-real-token-returns-the-card-that-made-it",
        "a-real-token-returns-its-maker-in-the-upkeep",
        "a-real-token-that-left-returns-its-maker-to-hand",
    ],
)];

pub const HOMES: &[(M, &str)] = &[(
    M::TokenAbilityKeepsItsMakersName,
    "gx-front::lower::tokens",
)];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(_: M) -> &'static str {
    "token-ability-keeps-its-makers-name"
}
