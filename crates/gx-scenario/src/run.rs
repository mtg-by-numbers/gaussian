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

pub use engine::CoreEngine;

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
    let seat_ok = |s: dsl::Seat| s.0 < sc.seats;
    let mut handles: BTreeMap<String, u32> = BTreeMap::new();
    let mut define = |h: &Option<String>, line: u32, out: &mut Vec<Problem>| {
        if let Some(h) = h
            && let Some(first) = handles.insert(h.clone(), line)
        {
            out.push(Problem {
                line,
                msg: format!("@{h} already named at line {first}"),
            });
        }
    };
    let mut turn_seen = false;
    for Lined { line, item } in &sc.setup {
        let line = *line;
        match item {
            Setup::Tape(dsl::TapeEntry::Shuffle { seat: s, .. })
            | Setup::Tape(dsl::TapeEntry::Seating(s))
            | Setup::Life(s, _)
            | Setup::Priority(s) => {
                if !seat_ok(*s) {
                    out.push(Problem {
                        line,
                        msg: format!("{s} is beyond seats {}", sc.seats),
                    });
                }
            }
            Setup::Tape(_) => {}
            Setup::Mana(s, _) => {
                if !seat_ok(*s) {
                    out.push(Problem {
                        line,
                        msg: format!("{s} is beyond seats {}", sc.seats),
                    });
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
                if !seat_ok(*seat) {
                    out.push(Problem {
                        line,
                        msg: format!("{seat} is beyond seats {}", sc.seats),
                    });
                }
            }
            Setup::Card {
                owner,
                name,
                handle,
                flags,
                ..
            } => {
                if !seat_ok(*owner) {
                    out.push(Problem {
                        line,
                        msg: format!("{owner} is beyond seats {}", sc.seats),
                    });
                }
                if !card_name_ok(name) {
                    out.push(Problem {
                        line,
                        msg: format!("card name {name:?} is not well formed"),
                    });
                }
                for f in flags {
                    if let dsl::Flag::Controller(s) = f
                        && !seat_ok(*s)
                    {
                        out.push(Problem {
                            line,
                            msg: format!("controller {s} is beyond seats {}", sc.seats),
                        });
                    }
                }
                define(handle, line, &mut out);
            }
            Setup::Commander {
                owner,
                name,
                handle,
                ..
            } => {
                if !seat_ok(*owner) {
                    out.push(Problem {
                        line,
                        msg: format!("{owner} is beyond seats {}", sc.seats),
                    });
                }
                if !card_name_ok(name) {
                    out.push(Problem {
                        line,
                        msg: format!("card name {name:?} is not well formed"),
                    });
                }
                define(handle, line, &mut out);
            }
        }
    }
    if sc.start == dsl::Start::Play && !turn_seen {
        out.push(Problem {
            line: 0,
            msg: "start play needs a turn line in [setup]".into(),
        });
    }
    // An `attached @h` host is bound on an earlier setup line.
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
    let known = |h: &str| handles.contains_key(h);
    for Lined { line, item } in &sc.steps {
        let line = *line;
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
            Step::Expect(e) => match e {
                Expect::Life(s, _)
                | Expect::Count(s, _, _)
                | Expect::Decision(s, _, _)
                | Expect::Pool(s, _)
                | Expect::Lost(s)
                | Expect::Alive(s)
                | Expect::Poison(s, _)
                | Expect::Deck(s, _)
                | Expect::Winner(Some(s)) => seats.push(*s),
                Expect::Offered(_, _, args) => {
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
                | Expect::Mode(h, _)
                | Expect::Share(h, _, _)
                | Expect::Unattached(h)
                | Expect::Subtype(h, _, _) => used.push(h),
                Expect::AttachedTo(a, h) => {
                    used.push(a);
                    used.push(h);
                }
                Expect::Controller(h, s) => {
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
                Expect::Events(..)
                | Expect::TapeEmpty
                | Expect::NoDecision
                | Expect::Winner(None) => {}
            },
        }
        for h in used {
            if !known(h) {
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

/// Runs a parsed scenario: static checks, then setup, then the steps in order.
pub fn run<E: Engine>(sc: &Scenario, pin: &Pin, engine: &mut E) -> Outcome {
    let problems = check(sc, pin);
    if !problems.is_empty() {
        return Outcome::Invalid(problems);
    }
    // `[setup]` tape results are `Setup::Tape` items: the engine's setup
    // queues them before it builds the state, so a start game's shuffles and
    // seating read them (16 "Grammar"; REVIEW-neon F4).
    if let Err(Lined { line, item }) = engine.setup(sc) {
        return stopped(Vec::new(), line, "setup", item);
    }
    let mut spent: u32 = 0;
    let mut fails = Vec::new();
    let mut unknown = false;
    for Lined { line, item } in &sc.steps {
        match item {
            Step::Tape(t) => {
                if let Err(e) = engine.tape(t) {
                    return stopped(fails, *line, "tape", e);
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
                        return Outcome::Fail(fails);
                    }
                }
                Err(e) => return stopped(fails, *line, "action", e),
            },
            Step::Expect(e) => match engine.observe(e) {
                Observed::Holds => {}
                Observed::Differs(got) => fails.push(Problem {
                    line: *line,
                    msg: format!("expected {e:?}, engine has {got}"),
                }),
                Observed::Unknown => unknown = true,
                Observed::Broken(why) => fails.push(Problem {
                    line: *line,
                    msg: format!("expected {e:?}, engine error: {why}"),
                }),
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
        fails.push(Problem {
            line: 0,
            msg: format!("ends with an open {open} decision no `decision` expectation asserts"),
        });
    }
    if !fails.is_empty() {
        Outcome::Fail(fails)
    } else if unknown {
        Outcome::Dry
    } else {
        Outcome::Pass
    }
}

/// The outcome of a run the engine stopped at `line`. Facts that already
/// differed still fail the scenario: a later not-impl never hides them.
fn stopped(mut fails: Vec<Problem>, line: u32, what: &str, e: Refusal) -> Outcome {
    match e {
        Refusal::Refused(m) => {
            fails.push(Problem {
                line,
                msg: format!("{what} refused: {m}"),
            });
            Outcome::Fail(fails)
        }
        Refusal::NotImpl(_) if !fails.is_empty() => Outcome::Fail(fails),
        Refusal::NotImpl(msg) => Outcome::NotImpl(vec![Problem { line, msg }]),
    }
}

/// One scenario file's result, as the ledger reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunResult {
    /// Path relative to the repo root.
    pub path: String,
    pub name: String,
    pub cites: Vec<String>,
    pub seats: u8,
    pub outcome: Outcome,
}

/// The mutation check over the real engine's results (REVIEW-228 F4): a
/// passing scenario proves only the cited ids that some [`engine::Mutation`]
/// naming them makes it fail. Each pass is split in two: a `Pass` citing the
/// proven ids, and a `NotImpl` citing the rest with the reason, which the
/// ledger counts as `dry` (16 "Dry proves nothing"). Every other result is kept.
pub fn prove(root: &Path, pin: &Pin, good: Vec<RunResult>) -> Vec<RunResult> {
    let mut out = Vec::with_capacity(good.len());
    for r in good {
        if r.outcome != Outcome::Pass {
            out.push(r);
            continue;
        }
        let mut killed: Vec<&str> = Vec::new();
        for &(m, ids) in engine::Mutation::ALL {
            if !r.cites.iter().any(|c| ids.contains(&c.as_str())) {
                continue;
            }
            let bad = run_file(root, &root.join(&r.path), pin, &mut CoreEngine::mutant(m));
            if matches!(bad.outcome, Outcome::Fail(_)) {
                killed.extend(ids.iter().copied());
            }
        }
        let (proven, unproven): (Vec<String>, Vec<String>) = r
            .cites
            .iter()
            .cloned()
            .partition(|c| killed.contains(&c.as_str()));
        if !unproven.is_empty() {
            out.push(RunResult {
                cites: unproven.clone(),
                outcome: Outcome::NotImpl(vec![Problem {
                    line: 0,
                    msg: format!(
                        "passes, but no mutation it fails on breaks CR {}",
                        unproven.join(" ")
                    ),
                }]),
                ..r.clone()
            });
        }
        if !proven.is_empty() {
            out.push(RunResult { cites: proven, ..r });
        }
    }
    out
}

/// Every `scenarios/**/*.scn` under `root`, sorted by path.
pub fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.join("scenarios")];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "scn") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Parses and runs one file; layout problems (name, directory) count as invalid.
pub fn run_file<E: Engine>(root: &Path, path: &Path, pin: &Pin, engine: &mut E) -> RunResult {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            return RunResult {
                path: rel,
                name: String::new(),
                cites: Vec::new(),
                seats: 0,
                outcome: Outcome::Invalid(vec![Problem {
                    line: 0,
                    msg: format!("unreadable: {e}"),
                }]),
            };
        }
    };
    let sc = match dsl::parse(&text) {
        Ok(sc) => sc,
        Err(p) => {
            return RunResult {
                path: rel,
                name: String::new(),
                cites: Vec::new(),
                seats: 0,
                outcome: Outcome::Invalid(vec![p]),
            };
        }
    };
    let mut layout = Vec::new();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
    if stem.as_deref() != Some(sc.name.as_str()) {
        layout.push(Problem {
            line: 0,
            msg: format!("file name must be {}.scn", sc.name),
        });
    }
    let group = &sc.cites[0].item[..3];
    let dir = path
        .parent()
        .and_then(|d| d.file_name())
        .map(|d| d.to_string_lossy().into_owned());
    if dir.as_deref() != Some(group) {
        layout.push(Problem {
            line: 0,
            msg: format!("first cited id is in group {group}: file belongs in scenarios/{group}/"),
        });
    }
    let outcome = if layout.is_empty() {
        run(&sc, pin, engine)
    } else {
        Outcome::Invalid(layout)
    };
    RunResult {
        path: rel,
        cites: sc.cited().into_iter().map(str::to_string).collect(),
        name: sc.name,
        seats: sc.seats,
        outcome,
    }
}
