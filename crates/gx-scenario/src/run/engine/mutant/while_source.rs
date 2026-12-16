// group: WhileSource + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::while_source`: the wrong lowerings and
//! engine points of a continuous effect that lasts while its source stays on
//! the battlefield, stays controlled, or remains tapped (CR 611.2b).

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
    /// "For as long as it remains tapped" ends with the turn (wrong, CR 611.2b, 514.2).
    TappedEndsWithTurn,
    /// `WHILE_TAPPED` never ends when its source untaps or leaves (wrong, CR 611.2b).
    TappedNeverEnds,
    /// `WHILE_TAPPED` still makes an indefinite record when its source is
    /// already untapped on resolution (wrong, CR 611.2b).
    TappedBeginsUntapped,
    /// "For as long as it has a counter" ends with the turn (wrong, CR 611.2b, 514.2).
    CounterEndsWithTurn,
    /// `WHILE_COUNTER` never ends when the last counter goes (wrong, CR 611.2b, 122.1).
    CounterNeverEnds,
}

const CONTROL: &str = "a-real-control-effect-for-as-long-as-its-source-stays-ends-when-it-dies";
const LOSS: &str = "a-real-ability-removal-for-as-long-as-its-source-stays-ends-when-it-is-bounced";

const KEPT: &str = "a-real-control-effect-for-as-long-as-you-control-its-source-ends-when-it-dies";
const TAKEN: &str = "a-real-control-effect-for-as-long-as-you-control-its-source-ends-when-it-changes-hands";

const TAPPED_UNTAP: &str =
    "a-real-effect-for-as-long-as-its-source-remains-tapped-ends-when-it-untaps";
const TAPPED_LEAVE: &str =
    "a-real-effect-for-as-long-as-its-source-remains-tapped-ends-when-it-leaves";
const TAPPED_NEVER: &str =
    "a-real-effect-for-as-long-as-its-source-remains-tapped-never-begins-when-untapped-first";

const COUNTER: &str = "a-real-effect-for-as-long-as-it-has-a-counter-ends-with-the-last-counter";

pub const ALL: &[(M, &[&str])] = &[];

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TappedNeverEnds, "while-tapped-never-ends"),
    (M::TappedBeginsUntapped, "while-tapped-begins-untapped"),
    (M::CounterNeverEnds, "while-counter-never-ends"),
];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SourceEndsWithTurn, &["611.2b"], &[CONTROL, LOSS]),
    (M::ControlledEndsWithTurn, &["611.2b"], &[KEPT]),
    (M::ControlledIgnoresControl, &["611.2b"], &[TAKEN]),
    (M::TappedEndsWithTurn, &["611.2b"], &[TAPPED_UNTAP]),
    (M::TappedNeverEnds, &["611.2b"], &[TAPPED_UNTAP, TAPPED_LEAVE]),
    (M::TappedBeginsUntapped, &["611.2b"], &[TAPPED_NEVER]),
    (M::CounterEndsWithTurn, &["611.2b"], &[COUNTER]),
    (M::CounterNeverEnds, &["611.2b"], &[COUNTER]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::SourceEndsWithTurn, "gx-front::lower::effects"),
    (M::ControlledEndsWithTurn, "gx-front::lower::effects"),
    (M::ControlledIgnoresControl, "gx-front::lower::effects"),
    (M::TappedEndsWithTurn, "gx-front::lower::effects"),
    (M::TappedNeverEnds, "gx-view::ce::durations"),
    (M::TappedBeginsUntapped, "gx-core::exec::effect"),
    (M::CounterEndsWithTurn, "gx-front::lower::effects"),
    (M::CounterNeverEnds, "gx-view::ce::durations"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SourceEndsWithTurn => Some("while-source-ends-with-turn"),
        M::ControlledEndsWithTurn => Some("while-controlled-ends-with-turn"),
        M::ControlledIgnoresControl => Some("while-controlled-ignores-control"),
        M::TappedEndsWithTurn => Some("while-tapped-ends-with-turn"),
        M::CounterEndsWithTurn => Some("while-counter-ends-with-turn"),
        M::TappedNeverEnds | M::TappedBeginsUntapped | M::CounterNeverEnds => None,
    }
}
