// group: EngPayAskMana + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_pay_ask_mana`: the engine point for
//! offering ready mana abilities while a mana `kind::PAY` ask is open
//! (CR 605.3a, 118.12). Compiled in a debug build only.

group! {
    EngPayAskMana;
    /// A mana `kind::PAY` ask withholds ready mana abilities (`class::MANA`),
    /// violating CR 605.3a.
    PayAskNoMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::PayAskNoMana, "pay-ask-no-mana")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PayAskNoMana,
    &["605.3a", "118.12"],
    &["a-mana-ability-activates-during-a-resolving-payment-ask"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::PayAskNoMana, "gx-core::control::choose::pay")];
