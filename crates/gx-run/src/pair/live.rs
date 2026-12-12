//! `pair`'s live status: what a long run is doing, asked while it runs
//! (issue #4359).
//!
//! The game thread only stores plain counters into a [`Slot`] (atomics, no lock,
//! no allocation) at decision boundaries: after the legal list is built, after
//! the arm answered, after the answer was applied. The clock is read there and
//! nowhere else, never inside the engine or the search. A separate writer
//! thread reads the slots every few seconds and writes `<out>.live.json`
//! through a temporary file and a rename. It never waits on a game thread, so a
//! hung engine call still shows a growing time since the last transition.
//!
//! The file carries wall times, so it is never an input to a result file: the
//! result document, the play hashes and the recorded files are the same with
//! it on and off (`--live 0`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gx_core::control::{Decision, DecisionKind};
use gx_search::sim::Stop;

use super::game::{N, St};
use super::json::quote;

/// The file's schema version.
pub const SCHEMA: u32 = 1;
/// No seat is waited on.
const NONE: u8 = u8::MAX;

/// One seat's time in one worker's games.
#[derive(Default)]
struct SeatTime {
    think_ns: AtomicU64,
    engine_ns: AtomicU64,
    decisions: AtomicU64,
    longest_ns: AtomicU64,
    longest_turn: AtomicU32,
    longest_no: AtomicU64,
}

/// One worker's counters: written by its game thread, read by the writer.
pub struct Slot {
    start: Instant,
    seed: AtomicU64,
    rotation: AtomicU64,
    turn: AtomicU32,
    decisions: AtomicU64,
    cap: AtomicU64,
    /// Nanoseconds since the run began at the last applied answer.
    last_ns: AtomicU64,
    /// Nanoseconds since the run began when the decision was posed; the
    /// think time starts there.
    posed_ns: AtomicU64,
    /// The seat the game waits on, [`NONE`] between games.
    waiting: AtomicU8,
    kind: AtomicU8,
    options: AtomicU16,
    /// The turn plan's step the decision was posed in (a `step::id`).
    step: AtomicU8,
    /// Simulations done and the budget of the search at this decision.
    sims: AtomicU32,
    budget: AtomicU32,
    in_game: AtomicBool,
    seats: [SeatTime; N],
}

impl Slot {
    fn new(start: Instant) -> Slot {
        Slot {
            start,
            seed: AtomicU64::new(0),
            rotation: AtomicU64::new(0),
            turn: AtomicU32::new(0),
            decisions: AtomicU64::new(0),
            cap: AtomicU64::new(0),
            last_ns: AtomicU64::new(0),
            posed_ns: AtomicU64::new(0),
            waiting: AtomicU8::new(NONE),
            kind: AtomicU8::new(0),
            options: AtomicU16::new(0),
            step: AtomicU8::new(0),
            sims: AtomicU32::new(0),
            budget: AtomicU32::new(0),
            in_game: AtomicBool::new(false),
            seats: Default::default(),
        }
    }

    fn now(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// A game starts: the clock of its last transition starts too.
    pub fn begin(&self, seed: u64, cap: u64) {
        self.seed.store(seed, Relaxed);
        self.cap.store(cap, Relaxed);
        self.decisions.store(0, Relaxed);
        self.turn.store(0, Relaxed);
        self.last_ns.store(self.now(), Relaxed);
        self.in_game.store(true, Relaxed);
    }

    /// A decision is posed to `seat`: `kind`, `options` answers, in `turn`
    /// at `step`.
    pub fn posed(&self, seat: u8, kind: DecisionKind, options: u16, at: (u32, u8)) {
        let (turn, step) = at;
        self.step.store(step, Relaxed);
        self.sims.store(0, Relaxed);
        self.budget.store(0, Relaxed);
        self.kind.store(kind as u8, Relaxed);
        self.options.store(options, Relaxed);
        self.turn.store(turn, Relaxed);
        self.posed_ns.store(self.now(), Relaxed);
        self.waiting.store(seat, Relaxed);
    }

    /// The arm answered the decision posed to `seat`: the think time ends.
    /// Returns the clock for [`Slot::applied`].
    pub fn answered(&self, seat: u8) -> u64 {
        let t = self.now();
        if let Some(s) = self.seats.get(usize::from(seat)) {
            let think = t.saturating_sub(self.posed_ns.load(Relaxed));
            s.think_ns.fetch_add(think, Relaxed);
            s.decisions.fetch_add(1, Relaxed);
            if think > s.longest_ns.load(Relaxed) {
                s.longest_ns.store(think, Relaxed);
                s.longest_turn.store(self.turn.load(Relaxed), Relaxed);
                s.longest_no
                    .store(self.decisions.load(Relaxed) + 1, Relaxed);
            }
        }
        t
    }

    /// The answer was applied: a transition. `since` is [`Slot::answered`]'s clock.
    pub fn applied(&self, seat: u8, since: u64) {
        let t = self.now();
        if let Some(s) = self.seats.get(usize::from(seat)) {
            s.engine_ns.fetch_add(t.saturating_sub(since), Relaxed);
        }
        self.decisions.fetch_add(1, Relaxed);
        self.last_ns.store(t, Relaxed);
    }
}

/// What the run is, for the file's header.
pub struct Meta {
    pub arms: Vec<String>,
    pub lists: String,
    pub seeds: (u64, u64),
    pub commit: String,
    pub command: Vec<String>,
    /// Games the schedule plays, for the rate and the estimate.
    pub total: u64,
}

/// The run's counters: the slots and the game tallies.
pub struct Run {
    start: Instant,
    started_unix: u64,
    meta: Meta,
    slots: Mutex<Vec<Arc<Slot>>>,
    done: AtomicU64,
    stalled: AtomicU64,
    capped: AtomicU64,
}

thread_local! {
    static HERE: RefCell<Option<(Arc<Run>, Arc<Slot>)>> = const { RefCell::new(None) };
}

impl Run {
    /// A run's counters, the worker slots empty.
    #[allow(
        clippy::disallowed_methods,
        reason = "the live status is wall time by definition; it never reaches a result"
    )]
    pub fn new(meta: Meta) -> Arc<Run> {
        let started_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Arc::new(Run {
            start: Instant::now(),
            started_unix,
            meta,
            slots: Mutex::new(Vec::new()),
            done: AtomicU64::new(0),
            stalled: AtomicU64::new(0),
            capped: AtomicU64::new(0),
        })
    }

    /// A new worker slot of this run, installed for the calling thread until
    /// the guard drops.
    pub fn install(self: &Arc<Run>) -> Guard {
        let slot = Arc::new(Slot::new(self.start));
        self.slots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(slot.clone());
        HERE.with(|h| *h.borrow_mut() = Some((self.clone(), slot)));
        Guard
    }

    /// The calling thread's run, for a thread it spawns.
    pub fn current() -> Option<Arc<Run>> {
        HERE.with(|h| h.borrow().as_ref().map(|(r, _)| r.clone()))
    }
}

/// Uninstalls the calling thread's slot on drop.
pub struct Guard;

impl Drop for Guard {
    fn drop(&mut self) {
        HERE.with(|h| *h.borrow_mut() = None);
    }
}

/// The calling thread's slot, if a run is live.
pub fn slot() -> Option<Arc<Slot>> {
    HERE.with(|h| h.borrow().as_ref().map(|(_, s)| s.clone()))
}

/// A game begins on this thread.
pub fn begin(seed: u64, cap: u64) {
    if let Some(s) = slot() {
        s.begin(seed, cap);
    }
}

/// `dec` is posed in `g`, on a thread with a slot `p`.
pub fn posed(p: &Option<Arc<Slot>>, dec: &Decision, g: &St) {
    if let Some(s) = p {
        let at = (g.turn_plan.turn_no, g.turn_plan.cursor);
        s.posed(dec.answerer, dec.kind, dec.count, at);
    }
}

/// `dec` was answered; the clock for [`applied`].
pub fn answered(p: &Option<Arc<Slot>>, dec: &Decision) -> u64 {
    p.as_ref().map_or(0, |s| s.answered(dec.answerer))
}

/// `dec`'s answer was applied.
pub fn applied(p: &Option<Arc<Slot>>, dec: &Decision, since: u64) {
    if let Some(s) = p {
        s.applied(dec.answerer, since);
    }
}

/// A search's budget: [`Stop`] that never stops and stores the simulations done
/// where the writer reads them. The search's result is the same with it as
/// with [`gx_search::sim::Never`].
pub struct Sims(Option<Arc<Slot>>);

/// The probe of a search of `budget` simulations at the decision just posed.
pub fn sims(budget: u32) -> Sims {
    let s = slot();
    if let Some(s) = &s {
        s.budget.store(budget, Relaxed);
    }
    Sims(s)
}

impl Stop for Sims {
    #[inline]
    fn stop(&mut self, sims_done: u32) -> bool {
        if let Some(s) = &self.0 {
            s.sims.store(sims_done, Relaxed);
        }
        false
    }
}

/// The turn plan step `id`, by name.
pub fn step_name(id: u8) -> &'static str {
    const NAMES: [&str; 12] = [
        "untap",
        "upkeep",
        "draw",
        "main1",
        "begin_combat",
        "attackers",
        "blockers",
        "damage",
        "end_combat",
        "main2",
        "end",
        "cleanup",
    ];
    NAMES.get(usize::from(id)).copied().unwrap_or("?")
}

/// A game over: tallies. `stalled` and `capped` as the game's result said.
pub fn game_over(stalled: bool, capped: bool) {
    HERE.with(|h| {
        if let Some((r, s)) = h.borrow().as_ref() {
            r.done.fetch_add(1, Relaxed);
            r.stalled.fetch_add(u64::from(stalled), Relaxed);
            r.capped.fetch_add(u64::from(capped), Relaxed);
            s.waiting.store(NONE, Relaxed);
            s.in_game.store(false, Relaxed);
        }
    });
}

/// The rotation the next game on this thread plays.
pub fn rotation(r: usize) {
    if let Some(s) = slot() {
        s.rotation.store(r as u64, Relaxed);
    }
}

fn ms(ns: u64) -> u64 {
    ns / 1_000_000
}

impl Run {
    /// The file's text now.
    pub fn render(&self, done: bool) -> String {
        let now = u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let m = &self.meta;
        let games = self.done.load(Relaxed);
        let hours = now as f64 / 3.6e12;
        let rate = if hours > 0.0 {
            games as f64 / hours
        } else {
            0.0
        };
        let eta = (rate > 0.0 && games < m.total).then(|| (m.total - games) as f64 / rate * 3600.0);
        let list = |v: &[String]| v.iter().map(|s| quote(s)).collect::<Vec<_>>().join(",");
        let mut o = format!(
            "{{\"schema\":{SCHEMA},\"tool\":\"pair\",\"pid\":{},\"done\":{done},\"started_unix\":{},\"elapsed_ms\":{},\
\"commit\":{},\"arms\":[{}],\"lists\":{},\"seeds\":[{},{}],\"command\":[{}],\
\"games_done\":{games},\"games_total\":{},\"games_per_hour\":{rate:.2},\"eta_secs\":{},\
\"stalled\":{},\"capped\":{},\"workers\":[",
            std::process::id(),
            self.started_unix,
            ms(now),
            quote(&m.commit),
            list(&m.arms),
            quote(&m.lists),
            m.seeds.0,
            m.seeds.1,
            list(&m.command),
            m.total,
            eta.map_or("null".to_owned(), |e| format!("{e:.0}")),
            self.stalled.load(Relaxed),
            self.capped.load(Relaxed),
        );
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        for (i, s) in slots.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            worker(&mut o, s, now);
        }
        o.push_str("]}\n");
        o
    }
}

fn worker(o: &mut String, s: &Slot, now: u64) {
    let waiting = s.waiting.load(Relaxed);
    let in_game = s.in_game.load(Relaxed);
    let since = now.saturating_sub(s.last_ns.load(Relaxed));
    let wait = if waiting == NONE {
        "null".to_owned()
    } else {
        format!(
            "{{\"seat\":{waiting},\"kind\":{},\"options\":{}}}",
            quote(
                &DecisionKind::from_u8(s.kind.load(Relaxed))
                    .map_or("?".to_owned(), |k| format!("{k:?}"))
            ),
            s.options.load(Relaxed)
        )
    };
    o.push_str(&format!(
        "{{\"in_game\":{in_game},\"seed\":{},\"rotation\":{},\"turn\":{},\"decisions\":{},\
\"cap\":{},\"step\":\"{}\",\"sims_done\":{},\"sims_budget\":{},\"since_transition_ms\":{},\"waiting\":{wait},\"seat_time\":[",
        s.seed.load(Relaxed),
        s.rotation.load(Relaxed),
        s.turn.load(Relaxed),
        s.decisions.load(Relaxed),
        s.cap.load(Relaxed),
        step_name(s.step.load(Relaxed)),
        s.sims.load(Relaxed),
        s.budget.load(Relaxed),
        if in_game {
            ms(since).to_string()
        } else {
            "null".to_owned()
        },
    ));
    for (k, t) in s.seats.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"seat\":{k},\"think_ms\":{},\"engine_ms\":{},\"decisions\":{},\
\"longest_ms\":{},\"longest_turn\":{},\"longest_decision\":{}}}",
            ms(t.think_ns.load(Relaxed)),
            ms(t.engine_ns.load(Relaxed)),
            t.decisions.load(Relaxed),
            ms(t.longest_ns.load(Relaxed)),
            t.longest_turn.load(Relaxed),
            t.longest_no.load(Relaxed),
        ));
    }
    o.push_str("]}");
}

/// `<out>.live.json`.
pub fn path_for(out: &Path) -> PathBuf {
    let mut s = out.as_os_str().to_owned();
    s.push(".live.json");
    PathBuf::from(s)
}

/// Writes `text` to `path` through `<path>.tmp` and a rename.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// The writer thread: every `every`, until stopped, then once more with `done`.
pub struct Writer {
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl Writer {
    /// Starts writing `run` to `path` every `every`.
    pub fn start(run: Arc<Run>, path: PathBuf, every: Duration) -> Writer {
        let (tx, rx) = mpsc::channel::<()>();
        let join = std::thread::spawn(move || {
            let write = |done| {
                if let Err(e) = write_atomic(&path, &run.render(done)) {
                    eprintln!("pair: live status {}: {e}", path.display());
                }
            };
            while matches!(rx.recv_timeout(every), Err(mpsc::RecvTimeoutError::Timeout)) {
                write(false);
            }
            write(true);
        });
        Writer {
            stop: Some(tx),
            join: Some(join),
        }
    }

    /// Stops the writer after one last write that says `done`.
    pub fn finish(mut self) {
        self.stop.take();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
