//! `gx-scenario::run`: running a scenario against an engine.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) (LLD, Algorithms:
//! the run loop); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! The runner never reads a clock: a scenario's cost is capped by its transition
//! `budget`, and the 2 s kill belongs to the gate's process supervisor.
//! [`DryEngine`] executes nothing, so a clean run is [`Outcome::Dry`];
//! [`engine::CoreEngine`] runs gaussian's store and op interpreter.

pub mod engine;
mod files;
pub mod monitors;
pub mod reloads;
pub mod trials;

pub use engine::CoreEngine;
pub use files::{
    Credit, RunResult, Shown, files, has_site, par_map, prove, prove_by, prove_graded,
    prove_recording, prove_recording_with, run_file, run_file_traced, run_mutant, run_mutant_whole,
    run_real, run_real_par, shown, switch_off, threads, verdict_line,
};

use crate::dsl::{self, Arg, Expect, Lined, Problem, Scenario, Setup, Step, Verb};
use crate::ledger::Pin;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What an engine says about one expectation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observed {
    Holds,
    /// The engine's value, as text, when it differs.
    Differs(String),
    /// The engine cannot observe this fact yet.
    Unknown,
    /// The engine failed while observing (an engine or allocation error):
    /// the run fails at that line, never `dry` (F36; 16 "Dry proves nothing").
    Broken(String),
}

/// Why an engine did not take a setup, tape or action statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The engine refuses it: the scenario fails at that line.
    Refused(String),
    /// The engine cannot run it yet: the run stops and proves nothing
    /// ([`Outcome::NotImpl`], counted as `dry` by the ledger).
    NotImpl(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Refused(m) => f.write_str(m),
            Refusal::NotImpl(m) => write!(f, "not-impl: {m}"),
        }
    }
}

/// The seam the rules engine implements: set up, apply an action, observe.
pub trait Engine {
    /// Builds the starting state from the header and setup statements. It
    /// queues every `Setup::Tape` result first, in file order, so the setup
    /// itself can read them. A refusal carries the line of the statement
    /// it refuses, 0 for the header (16: "a `fail` at its line").
    fn setup(&mut self, sc: &Scenario) -> Result<(), Lined<Refusal>>;
    /// Queues one random result on the `Tape`.
    fn tape(&mut self, entry: &dsl::TapeEntry) -> Result<(), Refusal>;
    /// Answers the pending decision; returns the transitions it took.
    fn apply(&mut self, action: &dsl::Action) -> Result<u32, Refusal>;
    /// Checks one expected fact against the current state.
    fn observe(&mut self, expect: &Expect) -> Observed;
    /// A decision other than priority still open at the end of the run
    /// ("p1 choose"), which the run flags unless a `decision` expectation
    /// after the last action asserts it. None by default.
    fn open_decision(&mut self) -> Option<String> {
        None
    }
    /// What each `def` row's card did in the run ([`engine::acted`]); nothing
    /// by default.
    fn acted(&self, _defs: usize) -> Vec<(usize, Vec<String>)> {
        Vec::new()
    }
    /// The engine's name in a report: `real`, or the wrong engine's.
    fn label(&self) -> String {
        String::from("real")
    }
}

/// The engine that runs nothing: every action takes one transition, every fact is unknown.
#[derive(Default)]
pub struct DryEngine;

impl Engine for DryEngine {
    fn setup(&mut self, _sc: &Scenario) -> Result<(), Lined<Refusal>> {
        Ok(())
    }
    fn tape(&mut self, _entry: &dsl::TapeEntry) -> Result<(), Refusal> {
        Ok(())
    }
    fn apply(&mut self, _action: &dsl::Action) -> Result<u32, Refusal> {
        Ok(1)
    }
    fn observe(&mut self, _expect: &Expect) -> Observed {
        Observed::Unknown
    }
}

/// The result of one scenario run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Every expectation held.
    Pass,
    /// At least one expectation differed, an action was refused, or the budget ran out.
    Fail(Vec<Problem>),
    /// Well formed, but the engine observed nothing (the dry engine, or unknown facts).
    Dry,
    /// The file does not parse or fails the static checks.
    Invalid(Vec<Problem>),
    /// Well formed, but the engine cannot run a statement yet (the reason
    /// at its line). Like `Dry`, it proves nothing; the ledger counts it as `dry`.
    NotImpl(Vec<Problem>),
}

/// Why a run failed. Only [`Failure::Expectation`] lets a mutant's kill
/// credit an id (#807): a refusal, a spent budget, an observation error, an
/// open decision or a panic shows that the wrong engine went somewhere else,
/// not that a fact the cited rule fixes came out wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Failure {
    /// An `[expect]` fact differed. Wins over every other cause in one run.
    Expectation,
    /// The engine failed while observing a fact ([`Observed::Broken`]).
    Broken,
    /// The engine refused a setup statement or the header.
    Setup,
    /// The engine refused an action or a tape result.
    Refused,
    /// The run spent more transitions than its `budget`.
    Budget,
    /// A decision other than priority was left open and not asserted.
    OpenDecision,
    /// The engine panicked (caught by the mutation check, never by [`run`]).
    Panic,
}

impl Failure {
    /// The cause as one word, for reports.
    pub fn word(self) -> &'static str {
        match self {
            Failure::Expectation => "expectation",
            Failure::Broken => "observe-error",
            Failure::Setup => "setup",
            Failure::Refused => "refused",
            Failure::Budget => "budget",
            Failure::OpenDecision => "open-decision",
            Failure::Panic => "panic",
        }
    }
}

impl Outcome {
    /// The ledger column the outcome counts in: `not-impl` counts as `dry`
    /// (16 "The run loop": like `dry` it proves nothing).
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Pass => "pass",
            Outcome::Fail(_) => "fail",
            Outcome::Dry | Outcome::NotImpl(_) => "dry",
            Outcome::Invalid(_) => "invalid",
        }
    }
    /// The outcome's own name, one of 16's five: `pass`, `fail`, `dry`,
    /// `not-impl` and `invalid` (glossary additions, "outcome").
    pub fn name(&self) -> &'static str {
        match self {
            Outcome::NotImpl(_) => "not-impl",
            other => other.word(),
        }
    }
}

/// Is a card name well formed: 1 to 141 characters, printable, no outer spaces.
pub fn card_name_ok(name: &str) -> bool {
    let n = name.chars().count();
    (1..=141).contains(&n)
        && !name.starts_with(' ')
        && !name.ends_with(' ')
        && !name.chars().any(char::is_control)
        && !name.contains("  ")
}

/// Static checks: cited ids exist at the pin, seats in range, handles defined
/// once and before use, card names well formed.
pub fn check(sc: &Scenario, pin: &Pin) -> Vec<Problem> {
    let mut out = Vec::new();
    let mut p = |line: u32, msg: String| out.push(Problem { line, msg });
    for c in &sc.cites {
        if !pin.has(&c.item) {
            p(c.line, format!("CR {} is not an id at the pin", c.item));
        }
    }
    if let dsl::Source::CrExample(id) | dsl::Source::CrRule(id) = &sc.source
        && !pin.has(id)
    {
        p(0, format!("source {id}: not an id at the pin"));
    }
    if sc.format == "commander" && sc.start == dsl::Start::Game && sc.seats != 4 {
        p(0, "a commander game start seats 4".into());
    }
    let mut handles: BTreeMap<String, u32> = BTreeMap::new();
    let turn_seen = check_setup(sc, &mut handles, &mut out);
    if sc.start == dsl::Start::Play && !turn_seen {
        out.push(Problem {
            line: 0,
            msg: "start play needs a turn line in [setup]".into(),
        });
    }
    check_attached(sc, &handles, &mut out);
    let seat_ok = |s: dsl::Seat| s.0 < sc.seats;
    for Lined { line, item } in &sc.steps {
        let line = *line;
        // `token @h` binds its handle here.
        if let Step::Expect(Expect::Token(h, _)) = item {
            define(&mut handles, Some(h), line, &mut out);
        }
        let (used, seats) = step_refs(item, line, &mut out);
        for h in used {
            if !handles.contains_key(h) {
                out.push(Problem {
                    line,
                    msg: format!("@{h} is not named in [setup]"),
                });
            }
        }
        for s in seats {
            if !seat_ok(s) {
                out.push(Problem {
                    line,
                    msg: format!("{s} is beyond seats {}", sc.seats),
                });
            }
        }
    }
    if !sc.steps.iter().any(|s| matches!(s.item, Step::Expect(_))) {
        out.push(Problem {
            line: 0,
            msg: "no [expect] statement: a scenario must check something".into(),
        });
    }
    out
}

/// A seat past the scenario's seat count is a problem; `what` prefixes it.
fn seat_beyond(sc: &Scenario, what: &str, s: dsl::Seat, line: u32, out: &mut Vec<Problem>) {
    if s.0 >= sc.seats {
        out.push(Problem {
            line,
            msg: format!("{what}{s} is beyond seats {}", sc.seats),
        });
    }
}

/// A card name that is not well formed is a problem.
fn name_problem(name: &str, line: u32, out: &mut Vec<Problem>) {
    if !card_name_ok(name) {
        out.push(Problem {
            line,
            msg: format!("card name {name:?} is not well formed"),
        });
    }
}

/// The `[setup]` lines: seats in range, names well formed, handles named once.
/// Returns whether a `turn` line was seen.
fn check_setup(sc: &Scenario, handles: &mut BTreeMap<String, u32>, out: &mut Vec<Problem>) -> bool {
    let mut turn_seen = false;
    for Lined { line, item } in &sc.setup {
        let line = *line;
        match item {
            Setup::Tape(dsl::TapeEntry::Shuffle { seat: s, .. })
            | Setup::Tape(dsl::TapeEntry::Seating(s))
            | Setup::Life(s, _)
            | Setup::Rad(s, _)
            | Setup::Poison(s, _)
            | Setup::Energy(s, _)
            | Setup::Experience(s, _)
            | Setup::Tickets(s, _)
            | Setup::SpellsCast(s, _)
            | Setup::LandsPlayed(s, _)
            | Setup::Priority(s, _)
            | Setup::Mana(s, _) => seat_beyond(sc, "", *s, line, out),
            Setup::Tape(_) => {}
            Setup::Ext(f) => {
                for a in &f.args {
                    // The setup word `await @h ...` names a handle (a token
                    // not yet made); any other lane word only uses one.
                    if let dsl::Arg::Handle(h) = a
                        && matches!(
                            f.word,
                            "await" | "await-copy" | "await-spell-copy" | "await-ability"
                        )
                        && std::ptr::eq(a, &f.args[0])
                    {
                        define(handles, Some(h), line, out);
                    }
                    if let dsl::Arg::Seat(s) = a {
                        seat_beyond(sc, "", *s, line, out);
                    }
                }
            }
            Setup::Turn { seat, .. } => {
                if turn_seen {
                    out.push(Problem {
                        line,
                        msg: "a second turn line".into(),
                    });
                }
                turn_seen = true;
                seat_beyond(sc, "", *seat, line, out);
            }
            Setup::Card {
                owner,
                name,
                handle,
                flags,
                ..
            } => {
                seat_beyond(sc, "", *owner, line, out);
                name_problem(name, line, out);
                for f in flags {
                    if let dsl::Flag::Controller(s) = f {
                        seat_beyond(sc, "controller ", *s, line, out);
                    }
                }
                define(handles, handle.as_deref(), line, out);
            }
            Setup::Commander {
                owner,
                name,
                handle,
                ..
            } => {
                seat_beyond(sc, "", *owner, line, out);
                name_problem(name, line, out);
                define(handles, handle.as_deref(), line, out);
            }
        }
    }
    turn_seen
}

/// Binds a handle at a line; a second binding is a problem.
fn define(handles: &mut BTreeMap<String, u32>, h: Option<&str>, line: u32, out: &mut Vec<Problem>) {
    if let Some(h) = h
        && let Some(first) = handles.insert(h.to_string(), line)
    {
        out.push(Problem {
            line,
            msg: format!("@{h} already named at line {first}"),
        });
    }
}

/// An `attached @h` host is bound on an earlier setup line.
fn check_attached(sc: &Scenario, handles: &BTreeMap<String, u32>, out: &mut Vec<Problem>) {
    for Lined { line, item } in &sc.setup {
        let Setup::Card { flags, .. } = item else {
            continue;
        };
        for f in flags {
            if let dsl::Flag::Attached(h) = f
                && handles.get(h.as_str()).is_none_or(|at| at >= line)
            {
                out.push(Problem {
                    line: *line,
                    msg: format!("attached @{h}: bind it on an earlier setup line"),
                });
            }
        }
    }
}

/// The handles and seats a step names, with the step's own problems pushed to `out`.
fn step_refs<'a>(
    item: &'a Step,
    line: u32,
    out: &mut Vec<Problem>,
) -> (Vec<&'a str>, Vec<dsl::Seat>) {
    let mut used: Vec<&str> = Vec::new();
    let mut seats: Vec<dsl::Seat> = Vec::new();
    match item {
        Step::Act(a) => {
            seats.push(a.seat);
            for arg in &a.args {
                match arg {
                    Arg::Handle(h) => used.push(h),
                    Arg::Seat(s) => seats.push(*s),
                    Arg::Name(n) if !card_name_ok(n) => out.push(Problem {
                        line,
                        msg: format!("card name {n:?} is not well formed"),
                    }),
                    _ => {}
                }
            }
            if a.verb == Verb::Op && a.args.len() > 8 {
                out.push(Problem {
                    line,
                    msg: "op takes at most 7 operands".into(),
                });
            }
        }
        Step::Tape(dsl::TapeEntry::Shuffle { seat, .. })
        | Step::Tape(dsl::TapeEntry::Seating(seat)) => seats.push(*seat),
        Step::Tape(_) => {}
        Step::Expect(e) => expect_uses(e, &mut used, &mut seats),
    }
    (used, seats)
}

/// The handles and the seats the expectation `e` names.
fn expect_uses<'a>(e: &'a Expect, used: &mut Vec<&'a str>, seats: &mut Vec<dsl::Seat>) {
    match e {
        Expect::Life(s, _)
        | Expect::Count(s, _, _)
        | Expect::Decision(s, _, _)
        | Expect::Pool(s, _)
        | Expect::Lost(s)
        | Expect::Alive(s)
        | Expect::Poison(s, _)
        | Expect::Rad(s, _)
        | Expect::Energy(s, _)
        | Expect::Experience(s, _)
        | Expect::Tickets(s, _)
        | Expect::Deck(s, _)
        | Expect::Winner(Some(s)) => seats.push(*s),
        Expect::Offered(_, _, args) | Expect::Ext(dsl::ExtFact { args, .. }) => {
            for a in args {
                match a {
                    dsl::Arg::Handle(h) => used.push(h),
                    dsl::Arg::Seat(s) => seats.push(*s),
                    _ => {}
                }
            }
        }
        Expect::Zone(h, _)
        | Expect::Stale(h)
        | Expect::Live(h)
        | Expect::Tapped(h)
        | Expect::Untapped(h)
        | Expect::Combat(h, _)
        | Expect::Castable(h, _)
        | Expect::Counter(h, _, _)
        | Expect::Damage(h, _)
        | Expect::Power(h, _)
        | Expect::Toughness(h, _)
        | Expect::Loyalty(h, _)
        | Expect::Defense(h, _)
        | Expect::Mode(h, _)
        | Expect::Share(h, _, _)
        | Expect::Unattached(h)
        | Expect::ChosenType(h, _)
        | Expect::ChosenColour(h, _)
        | Expect::ChosenWord(h, _)
        | Expect::Subtype(h, _, _)
        | Expect::Token(h, _) => used.push(h),
        Expect::AttachedTo(a, h) => {
            used.push(a);
            used.push(h);
        }
        Expect::Controller(h, s) | Expect::ChosenPlayer(h, s) => {
            used.push(h);
            seats.push(*s);
        }
        Expect::CmdDamage(s, h, _) => {
            seats.push(*s);
            used.push(h);
        }
        Expect::Library(s, hs) => {
            seats.push(*s);
            used.extend(hs.iter().map(String::as_str));
        }
        Expect::Events(..) | Expect::TapeEmpty | Expect::NoDecision | Expect::Winner(None) => {}
        Expect::Picked(ps) => {
            for p in ps {
                if let dsl::Pick::Card(h, _) = p {
                    used.push(h);
                }
            }
        }
    }
}

/// The handles the expectation `e` names.
pub(crate) fn expect_handles(e: &Expect) -> Vec<&str> {
    let mut used = Vec::new();
    expect_uses(e, &mut used, &mut Vec::new());
    used
}

/// Runs a parsed scenario: static checks, then setup, then the steps in order.
pub fn run<E: Engine>(sc: &Scenario, pin: &Pin, engine: &mut E) -> Outcome {
    run_traced(sc, pin, engine).0
}

/// [`run`], with the cause when the outcome is [`Outcome::Fail`] (`None`
/// otherwise). An `[expect]` fact that differed is the cause even when a
/// refusal or the budget stopped the run later.
pub fn run_traced<E: Engine>(
    sc: &Scenario,
    pin: &Pin,
    engine: &mut E,
) -> (Outcome, Option<Failure>) {
    let problems = check(sc, pin);
    if !problems.is_empty() {
        return (Outcome::Invalid(problems), None);
    }
    // `[setup]` tape results are `Setup::Tape` items: the engine's setup
    // queues them before it builds the state, so a start game's shuffles and
    // seating read them (16 "Grammar").
    if let Err(Lined { line, item }) = engine.setup(sc) {
        return stopped(Vec::new(), None, line, "setup", item);
    }
    let mut spent: u32 = 0;
    let mut fails = Vec::new();
    // The first cause seen among the facts: a differing fact outranks an
    // observation error.
    let mut cause: Option<Failure> = None;
    let mut unknown = false;
    for Lined { line, item } in &sc.steps {
        match item {
            Step::Tape(t) => {
                if let Err(e) = engine.tape(t) {
                    return stopped(fails, cause, *line, "tape", e);
                }
            }
            Step::Act(a) => match engine.apply(a) {
                Ok(n) => {
                    spent = spent.saturating_add(n);
                    if spent > sc.budget {
                        fails.push(Problem {
                            line: *line,
                            msg: format!("over budget: {spent} transitions, budget {}", sc.budget),
                        });
                        return (Outcome::Fail(fails), Some(cause.unwrap_or(Failure::Budget)));
                    }
                }
                Err(e) => return stopped(fails, cause, *line, "action", e),
            },
            Step::Expect(e) => match engine.observe(e) {
                Observed::Holds => {}
                Observed::Differs(got) => {
                    cause = Some(Failure::Expectation);
                    fails.push(Problem {
                        line: *line,
                        msg: format!("expected {e:?}, engine has {got}"),
                    });
                }
                Observed::Unknown => unknown = true,
                Observed::Broken(why) => {
                    cause = cause.or(Some(Failure::Broken));
                    fails.push(Problem {
                        line: *line,
                        msg: format!("expected {e:?}, engine error: {why}"),
                    });
                }
            },
        }
    }
    // A choice left open at the end proves nothing about what follows it:
    // it must be asserted (`decision SEAT KIND`), or the run fails.
    let asserted = sc
        .steps
        .iter()
        .rev()
        .take_while(|s| !matches!(s.item, Step::Act(_)))
        .any(|s| {
            matches!(
                s.item,
                Step::Expect(Expect::Decision(..) | Expect::NoDecision)
            )
        });
    if fails.is_empty()
        && !asserted
        && let Some(open) = engine.open_decision()
    {
        cause = Some(Failure::OpenDecision);
        fails.push(Problem {
            line: 0,
            msg: format!("ends with an open {open} decision no `decision` expectation asserts"),
        });
    }
    if !fails.is_empty() {
        (Outcome::Fail(fails), cause)
    } else if unknown {
        (Outcome::Dry, None)
    } else {
        (Outcome::Pass, None)
    }
}

/// The outcome of a run the engine stopped at `line`. Facts that already
/// differed still fail the scenario: a later not-impl never hides them, and
/// they stay the cause (`cause`).
fn stopped(
    mut fails: Vec<Problem>,
    cause: Option<Failure>,
    line: u32,
    what: &str,
    e: Refusal,
) -> (Outcome, Option<Failure>) {
    match e {
        Refusal::Refused(m) => {
            fails.push(Problem {
                line,
                msg: format!("{what} refused: {m}"),
            });
            let own = if what == "setup" {
                Failure::Setup
            } else {
                Failure::Refused
            };
            (Outcome::Fail(fails), Some(cause.unwrap_or(own)))
        }
        Refusal::NotImpl(_) if !fails.is_empty() => (Outcome::Fail(fails), cause),
        Refusal::NotImpl(msg) => (Outcome::NotImpl(vec![Problem { line, msg }]), None),
    }
}
