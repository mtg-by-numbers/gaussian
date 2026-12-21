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
//!
//! With `GX_TRACE_DIR` set the game runs under the `Full` journal and its event
//! trace goes to `<dir>/<decks>/s<seed>-<policy>[-c<N>].ndjson` (`trace`, over
//! `gx_log::trace`); unset, it runs as before. [`Opts::concede`] has a seat
//! concede between two answers (CR 104.3a), as a session lets it: about one
//! decision in that many.

use std::fmt::Write as _;

use gx_core::control::Decision;
use gx_core::legal::operand::{self, Action};
use gx_policy::Policies;
use std::path::Path;

use crate::pair::arm;
use crate::pair::game::{LEFT, Live, Source, Tables};

mod trace;
use trace::Logged;
pub use trace::Tap;

/// How [`play_with`] plays: who sits, and whether seats concede.
#[derive(Clone, Copy, Debug)]
pub struct Opts<'a> {
    /// The policy at every seat (`random`, `hbot`, ...).
    pub policy: &'a str,
    /// A seat concedes before about one decision in this many; 0: never.
    pub concede: u64,
    /// Where the game's trace goes, whatever the environment says.
    pub trace: Option<&'a Path>,
}

impl Default for Opts<'_> {
    fn default() -> Self {
        Opts {
            policy: "random",
            concede: 0,
            trace: None,
        }
    }
}

/// A SplitMix64 step: the concession draw, apart from every policy's draw.
const fn mix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The seat that concedes before this decision, if the draw says one does: a
/// seat still in the game, drawn from the game seed, the table's deck names and
/// the decision number (so two tables do not concede at the same decisions).
fn conceder(live: &Live, t: &Tables, concede: u64) -> Option<u8> {
    if concede == 0 {
        return None;
    }
    let table = match &t.source {
        Source::Fixed => live.seed,
        Source::Lists(stems) => stems
            .iter()
            .flat_map(|s| s.bytes())
            .fold(live.seed, |h, b| mix(h ^ u64::from(b))),
    };
    let draw = mix(table ^ live.decisions.wrapping_mul(0x2545_F491_4F6C_DD1D));
    if !draw.is_multiple_of(concede) {
        return None;
    }
    let left = live.g.header.seat_fields[LEFT];
    let live_seats: Vec<u8> = (0..live.seats as u8)
        .filter(|s| left & (1 << s) == 0)
        .collect();
    let pick = (draw / concede) as usize % live_seats.len().max(1);
    live_seats.get(pick).copied()
}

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
    play_with(t, seed, cap, tamper, &Opts::default())
}

/// [`play`] with the seats' policy and the concessions `o` names.
pub fn play_with(
    t: &Tables,
    seed: u64,
    cap: u64,
    tamper: &dyn Fn(&Decision, &mut Vec<u32>),
    o: &Opts<'_>,
) -> Result<Run, String> {
    let mut arms = arm::table(
        &Policies::builtin(),
        o.policy,
        o.policy,
        0,
        &t.book,
        &t.facts,
    )?;
    let mut log = Logged::open(t, seed, cap, o);
    let mut live = log.begin(t, seed)?;
    for (s, a) in arms.iter_mut().enumerate() {
        a.reset(live.seed, s as u8);
    }
    let mut run = Run {
        decisions: 0,
        fault: None,
        stalled: None,
    };
    let end = loop {
        if live.decisions >= cap {
            break "cap";
        }
        let goes_on = match conceder(&live, t, o.concede) {
            Some(seat) => log.concede(&mut live, t, seat),
            None => Ok(true),
        };
        if let Some(end) = run.stopped(seed, &live, goes_on, String::new()) {
            break end;
        }
        let mut codes = live.codes(t);
        tamper(&live.dec, &mut codes);
        if codes.is_empty() {
            run.fault = Some(Fault::at(Kind::Empty, seed, &live, String::new()));
            break "empty-list";
        }
        let seat = usize::from(live.dec.answerer);
        let i = live.ask(t, live.seed, &mut *arms[seat], &codes);
        let code = codes.get(usize::from(i)).copied();
        let answered = code.map_or(String::new(), |c| describe(&live, c));
        let r = log.apply(&mut live, t, i, code.unwrap_or(0));
        if let Some(end) = run.stopped(seed, &live, r, answered) {
            break end;
        }
    };
    log.end(end);
    run.decisions = live.decisions;
    Ok(run)
}

impl Fault {
    /// A fault of game number `seed` at the decision `live` poses.
    fn at(kind: Kind, seed: u64, live: &Live, answered: String) -> Fault {
        Fault {
            kind,
            seed,
            decision: live.decisions,
            at: live.dec,
            detail: String::new(),
            answered,
        }
    }
}

impl Run {
    /// Reads an engine call's result: `None` while the game goes on, else why it stopped,
    /// with the fault or stall kept.
    fn stopped(
        &mut self,
        seed: u64,
        live: &Live,
        r: Result<bool, String>,
        answered: String,
    ) -> Option<&'static str> {
        match r {
            Ok(true) => None,
            Ok(false) => Some("over"),
            Err(e) if e.contains("Exec(") => {
                let detail = e;
                self.fault = Some(Fault {
                    detail,
                    ..Fault::at(Kind::Exec, seed, live, answered)
                });
                Some("exec-error")
            }
            Err(e) => {
                self.stalled = Some(Stall {
                    seed,
                    decision: live.decisions,
                    reason: e,
                });
                Some("stall")
            }
        }
    }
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
