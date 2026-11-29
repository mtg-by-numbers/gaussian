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
    /// Builds the starting state from the header and setup statements.
    fn setup(&mut self, sc: &Scenario) -> Result<(), Refusal>;
    /// Queues one random result on the `Tape`.
    fn tape(&mut self, entry: &dsl::TapeEntry) -> Result<(), Refusal>;
    /// Answers the pending decision; returns the transitions it took.
    fn apply(&mut self, action: &dsl::Action) -> Result<u32, Refusal>;
    /// Checks one expected fact against the current state.
    fn observe(&mut self, expect: &Expect) -> Observed;
}

/// The engine that runs nothing: every action takes one transition, every fact is unknown.
#[derive(Default)]
pub struct DryEngine;

impl Engine for DryEngine {
    fn setup(&mut self, _sc: &Scenario) -> Result<(), Refusal> {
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
    pub fn word(&self) -> &'static str {
        match self {
            Outcome::Pass => "pass",
            Outcome::Fail(_) => "fail",
            Outcome::Dry | Outcome::NotImpl(_) => "dry",
            Outcome::Invalid(_) => "invalid",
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
            Setup::Life(s, _) | Setup::Priority(s) => {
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
                | Expect::Decision(s, _)
                | Expect::Lost(s)
                | Expect::Alive(s) => seats.push(*s),
                Expect::Zone(h, _)
                | Expect::Stale(h)
                | Expect::Live(h)
                | Expect::Tapped(h)
                | Expect::Untapped(h)
                | Expect::Counter(h, _, _)
                | Expect::Damage(h, _)
                | Expect::Power(h, _)
                | Expect::Toughness(h, _) => used.push(h),
                Expect::Events(..) | Expect::TapeEmpty => {}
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
    let stop = |line: u32, what: &str, e: Refusal| match e {
        Refusal::NotImpl(m) => Outcome::NotImpl(vec![Problem { line, msg: m }]),
        Refusal::Refused(m) => Outcome::Fail(vec![Problem {
            line,
            msg: format!("{what} refused: {m}"),
        }]),
    };
    if let Err(e) = engine.setup(sc) {
        return stop(0, "setup", e);
    }
    let mut spent: u32 = 0;
    let mut fails = Vec::new();
    let mut unknown = false;
    for Lined { line, item } in &sc.steps {
        match item {
            Step::Tape(t) => {
                if let Err(e) = engine.tape(t) {
                    return stop(*line, "tape", e);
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
                Err(e) => {
                    return match stop(*line, "action", e) {
                        Outcome::Fail(mut f) => {
                            fails.append(&mut f);
                            Outcome::Fail(fails)
                        }
                        // Facts already differing still fail the scenario.
                        other if fails.is_empty() => other,
                        _ => Outcome::Fail(fails),
                    };
                }
            },
            Step::Expect(e) => match engine.observe(e) {
                Observed::Holds => {}
                Observed::Differs(got) => fails.push(Problem {
                    line: *line,
                    msg: format!("expected {e:?}, engine has {got}"),
                }),
                Observed::Unknown => unknown = true,
            },
        }
    }
    if !fails.is_empty() {
        Outcome::Fail(fails)
    } else if unknown {
        Outcome::Dry
    } else {
        Outcome::Pass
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
