// group: WhileSource + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::while_source`: the wrong lowerings of a
//! continuous effect that lasts while its source stays on the battlefield (CR
//! 611.2b), a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    WhileSource;
    /// The effect ends with the turn: it does not last while the source stays
    /// (wrong, CR 611.2b, 514.2).
    WhileSourceEndsWithTurn,
}

const CONTROL: &str = "a-real-control-effect-for-as-long-as-its-source-stays-ends-when-it-dies";
const LOSS: &str = "a-real-ability-removal-for-as-long-as-its-source-stays-ends-when-it-is-bounced";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::WhileSourceEndsWithTurn, &["611.2b"], &[CONTROL, LOSS]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::WhileSourceEndsWithTurn, "gx-front::lower::effects"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::WhileSourceEndsWithTurn => "while-source-ends-with-turn",
    }
}
