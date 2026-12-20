//! `gx-run::faults`: a check inside random games for faults no second engine
//! is needed to see: a decision posed with no option, and an `Exec` error.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-run`) and
//! `docs/hld/26-policies.md`. Issue #4476, part 1.
//!
//! Report only. Every posed decision's legal list is read; an empty one is
//! always a fault (the game cannot go on). An `apply` that fails with an
//! `Exec` error is a fault too, with its seed; today the harness counts it as
//! a stall. Any other stall (a `Halt`, another refusal) is told apart and
//! printed with its seed, decision and reason, and counted.

use std::fmt::Write as _;

use gx_core::control::Decision;
use gx_core::legal::operand::{self, Action};
use gx_policy::Policies;

use crate::pair::arm;
use crate::pair::game::{Live, Tables};

/// What went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A decision was posed and its list has no entry.
    Empty,
    /// `apply` failed with an `Exec` error of the op interpreter.
    Exec,
}

/// One fault, with what replays it: the game seed and the decision number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// Which fault.
    pub kind: Kind,
    /// The game seed.
    pub seed: u64,
    /// Decisions answered before the faulty one.
    pub decision: u64,
    /// The posed decision (its kind, topic and posing frame's offset).
    pub at: Decision,
    /// The engine's own words for an `Exec` fault; empty otherwise.
    pub detail: String,
    /// The answered option for an `Exec` fault: its code, its action and the card
    /// of a cast, activation or land play; empty otherwise.
    pub answered: String,
}

/// Another stall: the game ended at a `Halt` or a refusal that is no `Exec` error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stall {
    /// The game seed.
    pub seed: u64,
    /// Decisions answered before it.
    pub decision: u64,
    /// The harness's reason.
    pub reason: String,
}

impl Stall {
    /// One line: seed, decision number, reason.
    pub fn line(&self) -> String {
        format!(
            "stall seed={} decision={} {}",
            self.seed, self.decision, self.reason
        )
    }
}

/// The answered option as text: its code, its action and, for one that names a card in a
/// slot, the card id.
pub(crate) fn describe(live: &Live, code: u32) -> String {
    let slot = match operand::decode(code) {
        Action::Cast { slot, .. }
        | Action::Activate { slot, .. }
        | Action::PlayLand { slot, .. } => Some(slot),
        _ => None,
    };
    let card = slot
        .and_then(|s| live.g.slots.get(usize::from(s)))
        .map_or(String::new(), |s| format!(" card={}", s.card));
    format!(
        "answered={code:#010x} action={:?}{card}",
        operand::decode(code)
    )
}

impl Fault {
    /// One line: kind, seed, decision number, then the decision's kind, topic
    /// and frame offset.
    pub fn line(&self) -> String {
        let k = match self.kind {
            Kind::Empty => "empty-list",
            Kind::Exec => "exec-error",
        };
        let mut s = format!(
            "fault {k} seed={} decision={} kind={:?} topic={:?} frame={}",
            self.seed, self.decision, self.at.kind, self.at.topic, self.at.frame
        );
        if !self.answered.is_empty() {
            let _ = write!(s, " {}", self.answered);
        }
        if !self.detail.is_empty() {
            let _ = write!(s, " {}", self.detail);
        }
        s
    }
}

/// How one seed's game ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// Decisions answered and applied.
    pub decisions: u64,
    /// The fault that ended it, if it was one.
    pub fault: Option<Fault>,
    /// Another stall's reason (a `Halt`, a refusal that is no `Exec`).
    pub stalled: Option<Stall>,
}

/// Plays `seed`'s game with random seats to its end or `cap` decisions.
///
/// `tamper` sees each posed decision's list before it is read; the test's
/// mutant drops the last option of a list with it. The real check passes a
/// no-op. A tamper only removes from the end, so an index stays valid.
pub fn play(
    t: &Tables,
    seed: u64,
    cap: u64,
    tamper: &dyn Fn(&Decision, &mut Vec<u32>),
) -> Result<Run, String> {
    let mut arms = arm::table(
        &Policies::builtin(),
        "random",
        "random",
        0,
        &t.book,
        &t.facts,
    )?;
    let mut live = Live::begin(t, seed)?;
    for (s, a) in arms.iter_mut().enumerate() {
        a.reset(live.seed, s as u8);
    }
    let mut run = Run {
        decisions: 0,
        fault: None,
        stalled: None,
    };
    while live.decisions < cap {
        let mut codes = live.codes(t);
        tamper(&live.dec, &mut codes);
        let fault = |kind, live: &Live, detail: String, answered: String| Fault {
            kind,
            seed,
            decision: live.decisions,
            at: live.dec,
            detail,
            answered,
        };
        if codes.is_empty() {
            run.fault = Some(fault(Kind::Empty, &live, String::new(), String::new()));
            break;
        }
        let seat = usize::from(live.dec.answerer);
        let i = live.ask(t, live.seed, &mut *arms[seat], &codes);
        let answered = codes
            .get(usize::from(i))
            .map_or(String::new(), |&c| describe(&live, c));
        match live.apply(t, i) {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) if e.contains("Exec(") => {
                run.fault = Some(fault(Kind::Exec, &live, e, answered));
                break;
            }
            Err(e) => {
                run.stalled = Some(Stall {
                    seed,
                    decision: live.decisions,
                    reason: e,
                });
                break;
            }
        }
    }
    run.decisions = live.decisions;
    Ok(run)
}

/// The report of a seed range: every fault line, then the counts.
pub fn report(runs: &[Run]) -> String {
    let faults: Vec<&Fault> = runs.iter().filter_map(|r| r.fault.as_ref()).collect();
    let count = |k| faults.iter().filter(|f| f.kind == k).count();
    let mut out = String::new();
    for f in &faults {
        let _ = writeln!(out, "{}", f.line());
    }
    for st in runs.iter().filter_map(|r| r.stalled.as_ref()) {
        let _ = writeln!(out, "{}", st.line());
    }
    let _ = writeln!(
        out,
        "decisions: {} games, {} decisions, {} empty-list, {} exec-error, {} other stalls",
        runs.len(),
        runs.iter().map(|r| r.decisions).sum::<u64>(),
        count(Kind::Empty),
        count(Kind::Exec),
        runs.iter().filter(|r| r.stalled.is_some()).count()
    );
    out
}
