// group: WhileSource + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::while_source`: the wrong lowerings of a
//! continuous effect that lasts while its source stays on the battlefield (CR
//! 611.2b), a branch behind `toggle::on("name")` ([`toggle`] names it).

group! {
    WhileSource;
    /// The effect ends with the turn: it does not last while the source stays
    /// (wrong, CR 611.2b, 514.2).
    SourceEndsWithTurn,
    /// "For as long as you control it" ends with the turn (wrong, CR 611.2b, 514.2).
    ControlledEndsWithTurn,
    /// "For as long as you control it" lasts while the source stays, whoever
    /// controls it (wrong, CR 611.2b).
    ControlledIgnoresControl,
}

const CONTROL: &str = "a-real-control-effect-for-as-long-as-its-source-stays-ends-when-it-dies";
const LOSS: &str = "a-real-ability-removal-for-as-long-as-its-source-stays-ends-when-it-is-bounced";

const KEPT: &str = "a-real-control-effect-for-as-long-as-you-control-its-source-ends-when-it-dies";
const TAKEN: &str = "a-real-control-effect-for-as-long-as-you-control-its-source-ends-when-it-changes-hands";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SourceEndsWithTurn, &["611.2b"], &[CONTROL, LOSS]),
    (M::ControlledEndsWithTurn, &["611.2b"], &[KEPT]),
    (M::ControlledIgnoresControl, &["611.2b"], &[TAKEN]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SourceEndsWithTurn, "gx-front::lower::effects"),
    (M::ControlledEndsWithTurn, "gx-front::lower::effects"),
    (M::ControlledIgnoresControl, "gx-front::lower::effects"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::SourceEndsWithTurn => "while-source-ends-with-turn",
        M::ControlledEndsWithTurn => "while-controlled-ends-with-turn",
        M::ControlledIgnoresControl => "while-controlled-ignores-control",
    }
}
