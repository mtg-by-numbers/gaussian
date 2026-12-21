//! `gx-scenario::run::copies`: the position-copy checks over scenario runs
//! (`gx-ledger --copies`). While [`watch`] is on, every decision a scenario run
//! reaches is copied and each listed answer is applied to the copy
//! (`engine::copies`); what a copy showed is kept with the scenario's path and
//! the engine that ran it. A report: a run's verdict never changes. Design:
//! [16-scenarios.md](../../../../docs/hld/16-scenarios.md) ("Position-copy checks").

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// One thing a run's copies showed: the invariant, what was seen, and how often.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    /// `real`, or the wrong engine's name.
    pub engine: String,
    /// The scenario's repo-relative path.
    pub path: String,
    /// The invariant's catalog id.
    pub id: &'static str,
    /// The kind (`ERROR`, `NOOP`, ...), the decision's kind and topic, the answer's class and the detail.
    pub what: String,
    /// The decision of the run that first showed it, from 1, and the answer's code there.
    pub decision: u32,
    pub code: u32,
    /// Answers that showed it.
    pub count: u32,
}

impl Finding {
    /// One tab-separated line: `copy`, engine, path, id, what, decision, code, count.
    pub fn line(&self) -> String {
        let Finding {
            engine,
            path,
            id,
            what,
            decision,
            code,
            count,
        } = self;
        format!("copy\t{engine}\t{path}\t{id}\t{what}\t{decision}\t{code:#010x}\t{count}")
    }
}

/// What the copies of one or more runs covered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Armed runs.
    pub runs: u32,
    /// Decisions copied.
    pub decisions: u64,
    /// Answers listed at them, and answers applied.
    pub listed: u64,
    pub applied: u64,
    /// Decisions whose list was over the cap, and the answers left out there.
    pub cut: u64,
    pub left_out: u64,
    /// Answers that ended at a frame the engine has not built, or that the
    /// chance source refused: not judged.
    pub unbuilt: u64,
    pub no_chance: u64,
}

/// The most answers of one decision a copy takes; a longer list is cut to
/// this many spread evenly, and counted ([`Tally::cut`]).
pub const CAP: usize = 64;

/// One armed run: its findings by (id, what) and its tally.
#[derive(Default)]
struct Run {
    found: BTreeMap<(&'static str, String), (u32, u32, u32)>,
    tally: Tally,
}

static ON: AtomicBool = AtomicBool::new(false);
static FOUND: Mutex<Vec<Finding>> = Mutex::new(Vec::new());
static TALLY: Mutex<BTreeMap<String, Tally>> = Mutex::new(BTreeMap::new());

thread_local! {
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
}

/// Turns the copy checks on or off for every scenario run of this process.
pub fn watch(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// What the runs since the last call showed, sorted.
pub fn found() -> Vec<Finding> {
    let mut v = std::mem::take(&mut *FOUND.lock().unwrap_or_else(|e| e.into_inner()));
    v.sort();
    v
}

/// What the armed runs since the last call covered, by engine.
pub fn tallies() -> BTreeMap<String, Tally> {
    std::mem::take(&mut *TALLY.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Whether this thread's run is armed.
pub(crate) fn armed() -> bool {
    RUN.with_borrow(Option::is_some)
}

/// Notes `what` of invariant `id`, seen at the run's decision `decision` for the answer `code`.
pub(crate) fn note(id: &'static str, what: String, decision: u32, code: u32) {
    RUN.with_borrow_mut(|r| {
        if let Some(r) = r {
            r.found.entry((id, what)).or_insert((decision, code, 0)).2 += 1;
        }
    });
}

/// Adds to the armed run's tally.
pub(crate) fn tally(f: impl FnOnce(&mut Tally)) {
    RUN.with_borrow_mut(|r| {
        if let Some(r) = r {
            f(&mut r.tally);
        }
    });
}

/// Ends this thread's run: its findings as those of `engine` on `path`, and its tally.
fn taken(engine: &str, path: &str) -> (Vec<Finding>, Tally) {
    let Some(run) = RUN.take() else {
        return (Vec::new(), Tally::default());
    };
    let found = run.found.into_iter();
    let found = found.map(|((id, what), (decision, code, count))| Finding {
        engine: engine.to_owned(),
        path: path.to_owned(),
        id,
        what,
        decision,
        code,
        count,
    });
    (found.collect(), run.tally)
}

/// Runs `f` on this thread armed, whatever [`watch`] says, and returns what its
/// copies showed as findings of `engine` on `path`, and what they covered (a test's entry).
pub fn watched<R>(engine: &str, path: &str, f: impl FnOnce() -> R) -> (R, Vec<Finding>, Tally) {
    RUN.set(Some(Run::default()));
    let r = f();
    let (found, tally) = taken(engine, path);
    (r, found, tally)
}

/// Runs `f`, one scenario on `engine`, armed when [`watch`] is on; its findings
/// are kept also when `f` panics.
pub(crate) fn scope<R>(engine: &str, path: &str, f: impl FnOnce() -> R) -> R {
    struct Keep<'a>(&'a str, &'a str);
    impl Drop for Keep<'_> {
        fn drop(&mut self) {
            let (mut got, t) = taken(self.0, self.1);
            FOUND
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .append(&mut got);
            let mut all = TALLY.lock().unwrap_or_else(|e| e.into_inner());
            let sum = all.entry(self.0.to_owned()).or_default();
            sum.runs += 1;
            sum.decisions += t.decisions;
            sum.listed += t.listed;
            sum.applied += t.applied;
            sum.cut += t.cut;
            sum.left_out += t.left_out;
            sum.unbuilt += t.unbuilt;
            sum.no_chance += t.no_chance;
        }
    }
    if !ON.load(Ordering::Relaxed) {
        return f();
    }
    RUN.set(Some(Run::default()));
    let _keep = Keep(engine, path);
    f()
}
