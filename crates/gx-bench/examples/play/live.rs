//! `play`'s live status: what a long run is doing, asked while it runs (issue
//! #4359). The same file as `gx-run`'s `pair::live` (`<out>.live.json`, read by
//! its `live` command), with `"tool":"play"`: a game thread only stores plain
//! atomics at decision boundaries (posed, answered, applied); a writer thread
//! renders them every few seconds through a temporary file and a rename and
//! never waits on a game thread, so a hung engine call still shows a growing
//! time since the last transition.
//!
//! A seat that answers inside the engine's own step (the plain chooser) books
//! its time as engine time; a search or policy seat's think time ends when its
//! answer is chosen. The file carries wall times, so it is never an input to a
//! row or a summary: rows, hashes and the summary are the same with it on and off.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gx_core::control::{Decision, DecisionKind};
use gx_search::sim::Stop;

const SEATS: usize = 4;
const NONE: u8 = u8::MAX;
const STEPS: [&str; 12] = [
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
    order: AtomicU64,
    turn: AtomicU32,
    decisions: AtomicU64,
    cap: AtomicU64,
    last_ns: AtomicU64,
    posed_ns: AtomicU64,
    answered_ns: AtomicU64,
    waiting: AtomicU8,
    kind: AtomicU8,
    step: AtomicU8,
    options: AtomicU16,
    sims: AtomicU32,
    budget: AtomicU32,
    in_game: AtomicBool,
    seats: [SeatTime; SEATS],
}

impl Slot {
    fn new(start: Instant) -> Slot {
        Slot {
            start,
            seed: AtomicU64::new(0),
            order: AtomicU64::new(0),
            turn: AtomicU32::new(0),
            decisions: AtomicU64::new(0),
            cap: AtomicU64::new(0),
            last_ns: AtomicU64::new(0),
            posed_ns: AtomicU64::new(0),
            answered_ns: AtomicU64::new(0),
            waiting: AtomicU8::new(NONE),
            kind: AtomicU8::new(0),
            step: AtomicU8::new(0),
            options: AtomicU16::new(0),
            sims: AtomicU32::new(0),
            budget: AtomicU32::new(0),
            in_game: AtomicBool::new(false),
            seats: Default::default(),
        }
    }

    fn now(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    fn seat(&self, k: u8) -> Option<&SeatTime> {
        self.seats.get(usize::from(k))
    }
}

/// What the run is, for the file's header.
pub struct Meta {
    pub arms: Vec<String>,
    pub lists: String,
    pub seeds: (u64, u64),
    pub commit: String,
    pub command: Vec<String>,
    /// Games this run plays, for the rate and the estimate.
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
    static RUN: RefCell<Option<Arc<Run>>> = const { RefCell::new(None) };
}

impl Run {
    #[allow(
        clippy::disallowed_methods,
        reason = "the live status is wall time by definition; it never reaches a row"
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

    /// Makes this the calling thread's run: its worker threads [`attach`] to it.
    pub fn enter(self: &Arc<Run>) {
        RUN.with(|r| *r.borrow_mut() = Some(self.clone()));
    }

    /// Ends [`Run::enter`].
    pub fn leave() {
        RUN.with(|r| *r.borrow_mut() = None);
    }

    /// The calling thread's run, for a thread it spawns.
    pub fn current() -> Option<Arc<Run>> {
        RUN.with(|r| r.borrow().clone())
    }

    /// A new worker slot, installed on the calling thread (a worker thread).
    pub fn attach(self: &Arc<Run>) {
        let slot = Arc::new(Slot::new(self.start));
        self.slots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(slot.clone());
        HERE.with(|h| *h.borrow_mut() = Some((self.clone(), slot)));
    }
}

fn with(f: impl FnOnce(&Slot)) {
    HERE.with(|h| {
        if let Some((_, s)) = h.borrow().as_ref() {
            f(s);
        }
    });
}

/// A game of `order` and `seed` begins on this thread.
pub fn begin(order: usize, seed: u64, cap: u64) {
    with(|s| {
        s.seed.store(seed, Relaxed);
        s.order.store(order as u64, Relaxed);
        s.cap.store(cap, Relaxed);
        s.decisions.store(0, Relaxed);
        s.turn.store(0, Relaxed);
        s.last_ns.store(s.now(), Relaxed);
        s.in_game.store(true, Relaxed);
    });
}

/// `d` is posed in `turn` at `step`.
pub fn posed(d: &Decision, turn: u32, step: u8) {
    with(|s| {
        s.kind.store(d.kind as u8, Relaxed);
        s.options.store(d.count, Relaxed);
        s.turn.store(turn, Relaxed);
        s.step.store(step, Relaxed);
        s.sims.store(0, Relaxed);
        s.budget.store(0, Relaxed);
        let t = s.now();
        s.posed_ns.store(t, Relaxed);
        s.answered_ns.store(t, Relaxed);
        s.waiting.store(d.answerer, Relaxed);
    });
}

/// The answer to `d` is chosen: the think time ends.
pub fn answered(d: &Decision) {
    with(|s| {
        let t = s.now();
        s.answered_ns.store(t, Relaxed);
        let think = t.saturating_sub(s.posed_ns.load(Relaxed));
        if let Some(k) = s.seat(d.answerer) {
            k.think_ns.fetch_add(think, Relaxed);
            if think > k.longest_ns.load(Relaxed) {
                k.longest_ns.store(think, Relaxed);
                k.longest_turn.store(s.turn.load(Relaxed), Relaxed);
                k.longest_no.store(s.decisions.load(Relaxed) + 1, Relaxed);
            }
        }
    });
}

/// The answer to `d` was applied: a transition.
pub fn applied(d: &Decision) {
    with(|s| {
        let t = s.now();
        if let Some(k) = s.seat(d.answerer) {
            k.engine_ns
                .fetch_add(t.saturating_sub(s.answered_ns.load(Relaxed)), Relaxed);
            k.decisions.fetch_add(1, Relaxed);
        }
        s.decisions.fetch_add(1, Relaxed);
        s.last_ns.store(t, Relaxed);
    });
}

/// A game is over: tallies. `stalled` games had stalls, `capped` ended at a cap.
pub fn game_over(stalled: bool, capped: bool) {
    with(|s| {
        s.waiting.store(NONE, Relaxed);
        s.in_game.store(false, Relaxed);
    });
    HERE.with(|h| {
        if let Some((r, _)) = h.borrow().as_ref() {
            r.done.fetch_add(1, Relaxed);
            r.stalled.fetch_add(u64::from(stalled), Relaxed);
            r.capped.fetch_add(u64::from(capped), Relaxed);
        }
    });
}

/// A [`Stop`] that never stops a search and stores its simulations done.
pub struct Sims(Option<Arc<Slot>>);

/// The probe of a search of `budget` simulations at the decision just posed.
pub fn sims(budget: u32) -> Sims {
    let s = HERE.with(|h| h.borrow().as_ref().map(|(_, s)| s.clone()));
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
        let q = |s: &str| format!("{s:?}");
        let list = |v: &[String]| v.iter().map(|s| q(s)).collect::<Vec<_>>().join(",");
        let mut o = format!(
            "{{\"schema\":1,\"tool\":\"play\",\"pid\":{},\"done\":{done},\"started_unix\":{},\"elapsed_ms\":{},\
\"commit\":{},\"arms\":[{}],\"lists\":{},\"seeds\":[{},{}],\"command\":[{}],\
\"games_done\":{games},\"games_total\":{},\"games_per_hour\":{rate:.2},\"eta_secs\":{},\
\"stalled\":{},\"capped\":{},\"workers\":[",
            std::process::id(),
            self.started_unix,
            ms(now),
            q(&m.commit),
            list(&m.arms),
            q(&m.lists),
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
    let wait = if waiting == NONE {
        "null".to_owned()
    } else {
        let kind = DecisionKind::from_u8(s.kind.load(Relaxed));
        format!(
            "{{\"seat\":{waiting},\"kind\":\"{}\",\"options\":{}}}",
            kind.map_or("?".to_owned(), |k| format!("{k:?}")),
            s.options.load(Relaxed)
        )
    };
    let since = if in_game {
        ms(now.saturating_sub(s.last_ns.load(Relaxed))).to_string()
    } else {
        "null".to_owned()
    };
    o.push_str(&format!(
        "{{\"in_game\":{in_game},\"seed\":{},\"rotation\":{},\"turn\":{},\"decisions\":{},\
\"cap\":{},\"step\":\"{}\",\"sims_done\":{},\"sims_budget\":{},\"since_transition_ms\":{since},\
\"waiting\":{wait},\"seat_time\":[",
        s.seed.load(Relaxed),
        s.order.load(Relaxed),
        s.turn.load(Relaxed),
        s.decisions.load(Relaxed),
        s.cap.load(Relaxed),
        STEPS.get(usize::from(s.step.load(Relaxed))).unwrap_or(&"?"),
        s.sims.load(Relaxed),
        s.budget.load(Relaxed),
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

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// The writer thread: every `every`, until stopped, then once more with `done`.
pub struct Writer {
    stop: Option<Sender<()>>,
    join: Option<JoinHandle<()>>,
}

impl Writer {
    pub fn start(run: Arc<Run>, path: PathBuf, every: Duration) -> Writer {
        let (tx, rx) = mpsc::channel::<()>();
        let join = std::thread::spawn(move || {
            let write = |done| {
                if let Err(e) = write_atomic(&path, &run.render(done)) {
                    eprintln!("play: live status {}: {e}", path.display());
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
