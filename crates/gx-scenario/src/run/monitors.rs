//! `gx-scenario::run::monitors`: the rules monitors over scenario runs
//! (`gx-ledger --monitors`). While [`watch`] is on, every scenario run arms its
//! thread (`gx_state::mutant::monitor`), and what the engine's hook
//! (`gx_core::control::monitor`) saw broken is kept with the scenario's path and
//! the engine that ran it. A report: a run's verdict never changes. Design:
//! [16-scenarios.md](../../../../docs/hld/16-scenarios.md) ("Rules monitors").

use gx_core::control::monitor::{EVERY, Id};
use gx_state::mutant::monitor as sw;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// One invariant a run broke: the first check that saw it and how many did.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Finding {
    /// `real`, or the wrong engine's name.
    pub engine: String,
    /// The scenario's repo-relative path.
    pub path: String,
    /// The invariant's catalog id (`Id::name`).
    pub id: &'static str,
    /// Its clause.
    pub what: u8,
    /// The check that first saw it, from 1 in this run.
    pub check: u32,
    /// A slot, seat, row or error code.
    pub detail: u32,
    /// Checks that saw it.
    pub count: u32,
}

impl Finding {
    /// One tab-separated line: `monitor`, engine, path, id, clause, check, detail, count.
    pub fn line(&self) -> String {
        let Finding {
            engine,
            path,
            id,
            what,
            check,
            detail,
            count,
        } = self;
        format!("monitor\t{engine}\t{path}\t{id}\t{what}\t{check}\t{detail}\t{count}")
    }
}

static ON: AtomicBool = AtomicBool::new(false);
static FOUND: Mutex<Vec<Finding>> = Mutex::new(Vec::new());
static RUNS: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());

/// Turns the monitors on or off for every scenario run of this process.
pub fn watch(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// What the runs since the last call broke, sorted.
pub fn found() -> Vec<Finding> {
    let mut v = std::mem::take(&mut *FOUND.lock().unwrap_or_else(|e| e.into_inner()));
    v.sort();
    v
}

/// The armed runs since the last call, by engine: what a count of flagged
/// engines is out of.
pub fn runs() -> BTreeMap<String, u32> {
    std::mem::take(&mut *RUNS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// What this thread's monitors saw since they were armed, as findings of `engine` on `path`.
pub fn taken(engine: &str, path: &str) -> Vec<Finding> {
    let seen = sw::take().into_iter().filter(|b| b.count > 0);
    seen.filter_map(|b| {
        Some(Finding {
            engine: engine.to_owned(),
            path: path.to_owned(),
            id: Id::from_u8(b.id)?.name(),
            what: b.what,
            check: b.at,
            detail: b.detail,
            count: b.count,
        })
    })
    .collect()
}

/// Runs `f` on this thread armed, whatever [`watch`] says, and returns what it
/// broke as findings of `engine` on `path` (a test's entry).
pub fn watched<R>(engine: &str, path: &str, f: impl FnOnce() -> R) -> (R, Vec<Finding>) {
    sw::arm(EVERY);
    let r = f();
    let got = taken(engine, path);
    sw::arm(0);
    (r, got)
}

/// Runs `f`, one scenario on `engine`, armed when [`watch`] is on; its findings
/// are kept also when `f` panics.
pub(crate) fn scope<R>(engine: &str, path: &str, f: impl FnOnce() -> R) -> R {
    struct Keep<'a>(&'a str, &'a str);
    impl Drop for Keep<'_> {
        fn drop(&mut self) {
            let mut got = taken(self.0, self.1);
            sw::arm(0);
            FOUND
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .append(&mut got);
        }
    }
    // A thread armed by its own caller ([`watched`]) keeps its findings.
    if !ON.load(Ordering::Relaxed) || sw::armed() != 0 {
        return f();
    }
    sw::arm(EVERY);
    *RUNS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(engine.to_owned())
        .or_default() += 1;
    let _keep = Keep(engine, path);
    f()
}
