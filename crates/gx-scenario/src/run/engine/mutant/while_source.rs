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
    /// "Until the next end step" lasts through this turn's cleanup, and no longer (wrong, CR 611.2a,
    /// 513.1).
    NextEndStepIsThisTurn,
    /// The triggers of a step are matched before what lasts until that step ends (wrong, CR 500.4, 500.6).
    StepTriggersFirst,
}

const CONTROL: &str = "a-real-control-effect-for-as-long-as-its-source-stays-ends-when-it-dies";
const COPIED_TRIGGER: &str = "a-real-copied-end-step-trigger-does-not-trigger-as-the-copy-effect-ends";
const LOSS: &str = "a-real-ability-removal-for-as-long-as-its-source-stays-ends-when-it-is-bounced";

const KEPT: &str = "a-real-control-effect-for-as-long-as-you-control-its-source-ends-when-it-dies";
const TAKEN: &str = "a-real-control-effect-for-as-long-as-you-control-its-source-ends-when-it-changes-hands";

const TAPPED_UNTAP: &str =
    "a-real-effect-for-as-long-as-its-source-remains-tapped-ends-when-it-untaps";
const TAPPED_LEAVE: &str =
    "a-real-effect-for-as-long-as-its-source-remains-tapped-ends-when-it-leaves";
const COPIED_UNTAPPED: &str =
    "a-real-copy-made-while-its-source-is-untapped-never-begins-its-effect";

const COUNTER: &str = "a-real-effect-for-as-long-as-it-has-a-counter-ends-with-the-last-counter";

const END_STEP: &str =
    "a-real-copy-effect-until-the-next-end-step-ends-as-any-players-end-step-begins";
const NEXT_END_STEP: &str = "a-real-copy-effect-made-in-an-end-step-lasts-until-the-next-one";

pub const ALL: &[(M, &[&str])] = &[];

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TappedNeverEnds, "while-tapped-never-ends"),
    (M::TappedBeginsUntapped, "while-tapped-begins-untapped"),
    (M::CounterNeverEnds, "while-counter-never-ends"),
    (M::StepTriggersFirst, "until-step-ends-after-its-triggers"),
];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SourceEndsWithTurn, &["611.2b"], &[CONTROL, LOSS]),
    (M::ControlledEndsWithTurn, &["611.2b"], &[KEPT]),
    (M::ControlledIgnoresControl, &["611.2b"], &[TAKEN]),
    (M::TappedEndsWithTurn, &["611.2b"], &[TAPPED_UNTAP]),
    (M::TappedNeverEnds, &["611.2b"], &[TAPPED_UNTAP, TAPPED_LEAVE]),
    (M::TappedBeginsUntapped, &["611.2b"], &[COPIED_UNTAPPED]),
    (M::CounterEndsWithTurn, &["611.2b"], &[COUNTER]),
    (M::CounterNeverEnds, &["611.2b"], &[COUNTER]),
    (M::NextEndStepIsThisTurn, &["611.2a"], &[END_STEP, NEXT_END_STEP]),
    (M::StepTriggersFirst, &["611.2a"], &[COPIED_TRIGGER]),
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
    (M::NextEndStepIsThisTurn, "gx-front::lower::effects"),
    (M::StepTriggersFirst, "gx-core::act::commit"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SourceEndsWithTurn => Some("while-source-ends-with-turn"),
        M::ControlledEndsWithTurn => Some("while-controlled-ends-with-turn"),
        M::ControlledIgnoresControl => Some("while-controlled-ignores-control"),
        M::TappedEndsWithTurn => Some("while-tapped-ends-with-turn"),
        M::CounterEndsWithTurn => Some("while-counter-ends-with-turn"),
        M::NextEndStepIsThisTurn => Some("until-next-end-step-is-this-turn"),
        M::TappedNeverEnds
        | M::TappedBeginsUntapped
        | M::CounterNeverEnds
        | M::StepTriggersFirst => None,
    }
}
