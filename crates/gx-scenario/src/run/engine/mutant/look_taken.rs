// group: LookTaken + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::look_taken`: the wrong compile of "if you put a card
//! of a kind into your hand this way" after a reveal that takes one card (CR 608.2c, 701.20a),
//! a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    LookTaken;
    /// The test reads the cards the look left (the rest) instead of the cards it took.
    TakenReadsRest,
}

const STEM: &str = "a-real-reveal-two-takes-one-and-gains-life-only-for-an-artifact";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(M::TakenReadsRest, &["400.7j"], &[STEM])];

pub const HOMES: &[(M, &str)] = &[(M::TakenReadsRest, "gx-compile::routine::mill_this_way")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TakenReadsRest => "look-taken-reads-rest",
    }
}
