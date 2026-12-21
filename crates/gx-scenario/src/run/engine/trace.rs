//! `gx-scenario::run::engine::trace`: a scenario run's event trace.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md) ("gaussian
//! implements `Engine`"); the lines are `gx_log::trace`'s. With `GX_TRACE_DIR`
//! unset (every ordinary run) [`Trace`] is empty and each call here is one
//! test of an `Option`. Set, the real engine's run of a scenario goes to
//! `<dir>/<group>/<name>.ndjson`, and with `GX_TRACE_POINT` naming an engine
//! point (`*`: every one) that wrong engine's runs go to
//! `<dir>/<point>/<name>.ndjson` instead. The group and the name are read from
//! the scenario (its first cite's first three characters, its name), and the
//! header's `id` is built from them: the path of a corpus scenario, a template
//! case's name. A scenario of another origin (one a test or a tool writes in
//! line) gets the same guess: two of one name and group share a file, and the
//! `id` names no file that replays the run.
//!
//! The harness adds a `call` and a `ret` line around each `step`, `apply`,
//! departure, `op` and what follows an `op` (`settle`), so a reader tells the
//! engine's own rows from the ones a scenario's setup or an `op` wrote, and a
//! `dec` line at each posed decision. A run whose setup the engine refuses ends
//! `setup`; any other ends as the runner says (`Engine::ended`).
//!
//! Once the setup is done every row of the three runners is inside a call. A
//! harness that writes a position by direct emits after it (the vizier
//! harness, through `CoreEngine`'s own methods) is outside `Game::control`:
//! those rows have no `call` line, and the reader (`tools/tla/rows.py`) reports
//! each as a row outside a call. They are left so on purpose: they are no
//! engine call's, a run that has them is not one a checker of the engine's
//! moves should take, and the report says which run it is.

use super::{Counts, Layout, Mutation, ScenarioTape};
use crate::dsl::{Action, Scenario};
use gx_core::control::{self as ctl, Env, Outcome, StepError};
use gx_log::trace::{self, Head, Posed, Recorder};
use gx_state::event::Event;
use gx_state::journal::Full;
use std::path::Path;

/// A call line not yet written: it is dropped when the call only read the
/// decision already written down.
#[derive(Clone, Copy)]
struct Call {
    what: &'static str,
    arg: Option<(&'static str, u64)>,
}

/// The run's trace, or nothing.
#[derive(Default)]
pub struct Trace {
    rec: Option<Box<Recorder>>,
    call: Option<Call>,
    /// The call whose line is written and whose `ret` line is not.
    open: Option<&'static str>,
    /// Inside `Game::control`: rows no named call wrote are an `inject` call's.
    inside: bool,
    /// The rows and tag at the last `dec` line.
    posed: Option<(u64, u32)>,
    actions: u64,
}

/// A copy of a log records nothing: one file has one writer.
impl Clone for Trace {
    fn clone(&self) -> Self {
        Trace::default()
    }
}

impl core::fmt::Debug for Trace {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Trace({})", self.rec.is_some())
    }
}

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '.' | '_' | '-' => c,
            _ => '_',
        })
        .collect()
}

impl Trace {
    /// The trace of `sc` on the engine `mutation` makes, when the environment asks for it.
    pub(super) fn open(sc: &Scenario, mutation: Mutation, dir: Option<&Path>) -> Trace {
        let named = dir.is_some();
        let Some(dir) = dir.map(Path::to_owned).or_else(trace::dir) else {
            return Trace::default();
        };
        // An engine told where to write records whichever engine it is.
        let want = match named {
            true if mutation != Mutation::None => "*".to_owned(),
            true => String::new(),
            false => std::env::var(trace::ENV_POINT).unwrap_or_default(),
        };
        let group = sc.cites.first().and_then(|c| c.item.get(..3));
        let group = safe(group.unwrap_or("none"));
        let point = mutation.engine_point().unwrap_or("");
        let sub = match mutation {
            Mutation::None if want.is_empty() => group.clone(),
            Mutation::None => return Trace::default(),
            _ if asked(&want, point) => point.to_owned(),
            _ => return Trace::default(),
        };
        let name = safe(&sc.name);
        let template = name.starts_with("tpl-");
        let id = if template {
            name.clone()
        } else {
            format!("scenarios/{group}/{name}.scn")
        };
        let head = Head {
            harness: if template { "template" } else { "scenario" },
            id: &id,
            seats: sc.seats,
            point,
        };
        let path = dir.join(sub).join(format!("{name}.ndjson"));
        match Recorder::create(&path, &head) {
            Ok(mut r) => {
                // Until the setup is done, a run that stops is a setup the engine refused.
                r.end(SETUP);
                Trace {
                    rec: Some(Box::new(r)),
                    ..Trace::default()
                }
            }
            Err(e) => {
                eprintln!("trace: {}: {e}", path.display());
                Trace::default()
            }
        }
    }

    /// Whether a trace is being written.
    pub(super) fn on(&self) -> bool {
        self.rec.is_some()
    }

    /// One appended event row, with the words staged for it.
    pub(super) fn row(&mut self, ev: &Event) {
        if let Some(r) = self.rows() {
            r.row(ev);
        }
    }
    /// The words staged for the next row.
    pub(super) fn staged(&mut self, words: &[u16]) {
        if let Some(r) = self.rows() {
            r.staged(words);
        }
    }
    /// The log dropped its newest `drop` rows.
    pub(super) fn rollback(&mut self, drop: u64) {
        if let Some(r) = self.rows() {
            r.rollback(drop);
        }
    }
    /// The recorder, for a line: a waiting call line goes out first.
    fn rows(&mut self) -> Option<&mut Recorder> {
        let r = self.rec.as_deref_mut()?;
        if let Some(c) = self.call.take() {
            r.line("call", c.what, c.arg.as_slice(), "");
            self.open = Some(c.what);
        }
        Some(r)
    }

    /// The setup is done: the `play` line. From here the runner says how the run ended.
    pub(super) fn play(&mut self) {
        if let Some(r) = self.rows() {
            r.line("note", "play", &[], "");
            r.end("");
        }
    }

    /// How the run ended, for the trace's last line.
    pub(super) fn end(&mut self, how: &str) {
        if let Some(r) = self.rec.as_deref_mut() {
            r.end(how);
        }
    }

    /// The scenario's next action, by its ordinal, seat and verb.
    pub(super) fn action(&mut self, a: &Action) {
        if self.rec.is_none() {
            return;
        }
        self.actions += 1;
        let (n, seat) = (self.actions, u64::from(a.seat.0));
        if let Some(r) = self.rows() {
            r.line_fmt(
                "note",
                "action",
                format_args!("{n} p{} {:?}", seat + 1, a.verb),
            );
        }
    }

    /// An engine call starts: `what`, with one number (an index, a seat mask).
    pub(super) fn call(&mut self, what: &'static str, arg: Option<(&'static str, u64)>) {
        let Some(rec) = self.rec.as_deref_mut() else {
            return;
        };
        if self.open.take().is_some_and(unnamed) {
            rec.line("ret", "ok", &[], "");
        }
        self.call = Some(Call { what, arg });
    }

    /// `Game::control` starts: the harness enters the engine. Rows written there outside
    /// a named call (`step`, `apply`, `leave`, `op`) are the harness placing a position by
    /// engine functions (a turn entered at a written step, a frame pushed, mana injected);
    /// they go between an `inject` call line and its `ret`.
    pub(super) fn enter(&mut self) {
        self.inside = self.rec.is_some();
        self.arm();
    }

    fn arm(&mut self) {
        if self.inside && self.call.is_none() && self.open.is_none() {
            let (what, arg) = (INJECT, None);
            self.call = Some(Call { what, arg });
        }
    }

    /// The call ended with `r`: its `ret` line and, at a decision, the `dec` line read
    /// from store `g`. A call that wrote no row and found the decision already written
    /// down leaves no line at all.
    pub(super) fn ret<G: Layout, T: Posing, E: core::fmt::Debug>(
        &mut self,
        g: &G,
        r: &Result<T, E>,
    ) {
        let Some(rows) = self.rec.as_ref().map(|x| x.rows()) else {
            return;
        };
        let dec = r.as_ref().ok().and_then(Posing::posed);
        if self.call.is_some() && dec.is_some_and(|d| self.posed == Some((rows, d.tag))) {
            self.call = None;
            self.arm();
            return;
        }
        let Some(rec) = self.rows() else {
            return;
        };
        match r {
            Err(e) => rec.line_fmt("ret", "err", format_args!("{e:?}")),
            Ok(o) => match o.halt() {
                Some(k) => rec.line_fmt("ret", "halt", format_args!("{k:?}")),
                None => rec.line("ret", o.word(), &[], ""),
            },
        }
        if let Some(d) = dec {
            rec.decision(g, &d);
            self.posed = Some((rows, d.tag));
        }
        self.open = None;
        self.arm();
    }
}

/// The name of the call the harness's own engine entries are written under.
const INJECT: &str = "inject";
/// The name of the call that follows a successful `op` ([`settle`]).
const SETTLE: &str = "settle";
/// How a run ends that stops before its setup is done.
const SETUP: &str = "setup";

/// A call whose `call` line waits for its first row and whose `ret` line is
/// `Game::control`'s end.
fn unnamed(what: &'static str) -> bool {
    what == INJECT || what == SETTLE
}

/// Whether `want` (`GX_TRACE_POINT`: `*`, or engine points with commas between) names
/// the wrong engine at `point`; the real engine has no point and is never named.
fn asked(want: &str, point: &str) -> bool {
    !point.is_empty() && (want == "*" || want.split(',').any(|w| w == point))
}

/// `Game::control` ends: an `inject` or `settle` call that wrote rows gets its `ret`
/// line and the decision the store holds, or `err` when the harness's entry `failed`;
/// one that wrote none leaves no line.
pub(super) fn exit<G: Layout>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut Counts,
    env: &mut Env<'_, ScenarioTape>,
    failed: Option<&StepError>,
) {
    let t = &mut log.trace;
    if !core::mem::take(&mut t.inside) {
        return;
    }
    if t.call.is_some_and(|c| unnamed(c.what)) {
        t.call = None;
    }
    if !t.open.is_some_and(unnamed) {
        return;
    }
    if let Some(e) = failed {
        return t.ret(&*g, &Err::<(), _>(e));
    }
    let posed = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env).decision();
    log.trace.ret(&*g, &posed);
}

fn posed_of(d: &ctl::Decision) -> Posed {
    Posed {
        seat: d.seat,
        answerer: d.answerer,
        kind: d.kind as u8,
        topic: d.topic as u8,
        frame: d.frame,
        count: d.count,
        tag: d.tag,
    }
}

/// What an engine call returned, as the `ret` line names it.
pub(super) trait Posing {
    /// The decision it stopped at.
    fn posed(&self) -> Option<Posed> {
        None
    }
    /// The frame kind it halted at.
    fn halt(&self) -> Option<ctl::FrameKind> {
        None
    }
    /// The `ret` line's word.
    fn word(&self) -> &'static str {
        "ok"
    }
}

impl Posing for () {}

/// `control::game::leave`'s answer: whether a batch was proposed. When none was, the
/// engine wrote nothing: another seat's cast or activation is open and the concession
/// waits (CR 104.3a), or no seat of the mask is still in a game that goes on.
impl Posing for bool {
    fn word(&self) -> &'static str {
        if *self { "ok" } else { "blocked" }
    }
}

impl Posing for Option<ctl::Decision> {
    fn posed(&self) -> Option<Posed> {
        self.as_ref().map(posed_of)
    }
}

impl Posing for Outcome {
    fn posed(&self) -> Option<Posed> {
        match self {
            Outcome::Decision(d) => Some(posed_of(d)),
            _ => None,
        }
    }
    fn halt(&self) -> Option<ctl::FrameKind> {
        match self {
            Outcome::Halt(k) => Some(*k),
            _ => None,
        }
    }
    fn word(&self) -> &'static str {
        match self {
            Outcome::Decision(_) => "decision",
            Outcome::Over => "over",
            Outcome::Halt(_) => "halt",
        }
    }
}

/// `control::step` between its `call` and `ret` lines.
pub(super) fn step<G: Layout>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut Counts,
    env: &mut Env<'_, ScenarioTape>,
) -> Result<Outcome, StepError> {
    log.trace.call("step", None);
    let r = ctl::step::<Full, Counts, G, ScenarioTape>(g, d, log, env);
    log.trace.ret(&*g, &r);
    r
}

/// `control::apply` between its `call` and `ret` lines.
pub(super) fn apply<G: Layout>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut Counts,
    env: &mut Env<'_, ScenarioTape>,
    (tag, index): (u32, u16),
) -> Result<Outcome, StepError> {
    log.trace.call("apply", Some(("idx", u64::from(index))));
    let r = ctl::apply::<Full, Counts, G, ScenarioTape>(g, d, log, env, tag, index);
    log.trace.ret(&*g, &r);
    r
}

/// What follows an `op` that ran (16 "The run loop"): a departure the op left owed lands
/// (`control::game::settle`, CR 800.4a) and a `Priority` frame on top is opened again
/// (`control::priority::after_injected`, CR 117.5). These are the engine's moves, so
/// their rows are a `settle` call's, not an `inject`'s; the `ret` line is
/// `Game::control`'s end ([`exit`]), or here when a step fails.
pub(super) fn settle<G: Layout>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut Counts,
    env: &mut Env<'_, ScenarioTape>,
) -> Result<(), StepError> {
    log.trace.call(SETTLE, None);
    let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
    let r = ctl::game::settle(&mut cx).and_then(|_| ctl::priority::after_injected(&mut cx));
    if r.is_err() {
        log.trace.ret(&*g, &r);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::super::{CoreEngine, Either};
    use super::*;
    use gx_state::event::EventKind;
    use gx_state::journal::FullLog;

    /// `GX_TRACE_POINT` names engine points whole: `*` is every one, a list names its
    /// entries and no other, and no list names the real engine (it has no point).
    #[test]
    fn the_point_list_names_whole_points_and_never_the_real_engine() {
        assert!(asked("*", "a-b") && asked("a-b", "a-b") && asked("x,a-b,y", "a-b"));
        assert!(!asked("a", "a-b") && !asked("a-b-c,b", "a-b") && !asked("a-b ", "a-b"));
        assert!(!asked("", "a-b") && !asked("x,y", "a-b"));
        assert!(!asked("*", "") && !asked("", "") && !asked(",", ""));
    }

    /// Two seats at a priority decision in a main phase, nothing else.
    const HELD: &str = "scenario traced-entry\ncites 119.5\nsource cr-rule 119.5\nseats 2\nformat duel\n\n\
[setup]\ncard p1 library \"Filler Card\" x 5\ncard p2 library \"Filler Card\" x 5\nturn p1 main1\n\
priority p1\n\n[expect]\ndecision p1 priority main1\n";

    /// The harness enters the engine, writes a row and then fails: the rows are an `inject`
    /// call's and its `ret` line is `err` with the failure, never `ok`, and no `dec` line
    /// follows it.
    #[test]
    fn a_harness_entry_that_fails_after_a_row_ends_err() {
        let dir = std::env::temp_dir().join(format!("gx-trace-entry-{}", std::process::id()));
        let sc = crate::dsl::parse(HELD).expect("parses");
        let mut e = CoreEngine::new().tracing(&dir);
        let o = crate::run::run(&sc, &crate::ledger::Pin::parse("119.5\n"), &mut e);
        assert!(matches!(o, crate::run::Outcome::Pass), "{o:?}");
        let Some(Either::N2(game)) = e.game.as_mut() else {
            panic!("a two-seat game");
        };
        let r = game.control(|_, _, log, _| -> Result<(), StepError> {
            log.append(&Event::new(EventKind::PriorityTo, 0));
            Err(StepError::NoDecision)
        });
        assert!(r.is_err());
        drop(e);
        let text = std::fs::read_to_string(dir.join("119").join("traced-entry.ndjson"));
        let _ = std::fs::remove_dir_all(&dir);
        let text = text.expect("the trace");
        let lines: Vec<&str> = text.lines().collect();
        let n = lines.len();
        assert!(
            lines[n - 4].ends_with(",\"o\":\"inject\"}"),
            "{}",
            lines[n - 4]
        );
        assert!(
            lines[n - 3].contains("\"k\":\"PriorityTo\""),
            "{}",
            lines[n - 3]
        );
        assert!(
            lines[n - 2].starts_with("{\"t\":\"ret\",")
                && lines[n - 2].ends_with(",\"o\":\"err\",\"d\":\"NoDecision\"}"),
            "{}",
            lines[n - 2]
        );
        assert!(
            lines[n - 1].starts_with("{\"t\":\"end\","),
            "{}",
            lines[n - 1]
        );
    }
}
