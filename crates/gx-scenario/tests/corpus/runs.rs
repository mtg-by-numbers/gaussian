//! The corpus's runs, each made once per process: every scenario on the real engine, and
//! every wrong engine on every passing scenario its row is tried on. The corpus's checks
//! read one table of results; each check judges them by its own rule.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use gx_scenario::run::engine::Mutation;
use gx_scenario::run::monitors;
use gx_scenario::{ledger, run};

/// Runs the whole corpus on the clean core engine once per process.
pub(super) fn clean() -> &'static (PathBuf, ledger::Inputs, Vec<run::RunResult>) {
    static CLEAN: OnceLock<(PathBuf, ledger::Inputs, Vec<run::RunResult>)> = OnceLock::new();
    CLEAN.get_or_init(|| {
        let root = ledger::root().expect("repo root");
        let inputs = ledger::inputs(&root).expect("ledger inputs");
        monitors::watch(true);
        let results = run::run_real_par(&root, &inputs.pin);
        monitors::watch(false);
        *SEEN.lock().expect("the runs' findings") = monitors::found();
        (root, inputs, results)
    })
}

/// What the rules monitors saw broken in the runs of [`clean`].
static SEEN: Mutex<Vec<monitors::Finding>> = Mutex::new(Vec::new());

/// The questions with no answer that the runs of [`clean`] met, posed or ended by the
/// engine's net (`gx_core::control::no_answer`).
pub(super) fn unanswerable() -> Vec<String> {
    clean();
    let seen = SEEN.lock().expect("the runs' findings");
    let empty = |f: &&monitors::Finding| f.engine == "real" && f.id == "R-OFF-4" && f.what != 2;
    seen.iter().filter(empty).map(monitors::Finding::line).collect()
}

/// One wrong-engine run: `None` when the engine panicked.
type Wrong = Option<(run::RunResult, Option<run::Failure>)>;

/// Every row of `Mutation::all` on each passing scenario citing one of its ids, and every
/// row of `Mutation::scoped` on those of them it names, by engine and path.
fn table() -> &'static BTreeMap<(String, String), Wrong> {
    static TABLE: OnceLock<BTreeMap<(String, String), Wrong>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let (root, inputs, good) = clean();
        let mut jobs: BTreeMap<(String, String), Mutation> = BTreeMap::new();
        for g in good.iter().filter(|g| g.outcome == run::Outcome::Pass) {
            let stem = Path::new(&g.path).file_stem().and_then(|s| s.to_str());
            let cited = |ids: &[&str]| g.cites.iter().any(|c| ids.contains(&c.as_str()));
            let all = Mutation::all().filter(|(_, ids)| cited(ids)).map(|r| r.0);
            let scoped = Mutation::scoped()
                .filter(|(_, ids, stems)| cited(ids) && stems.iter().any(|s| Some(*s) == stem))
                .map(|r| r.0);
            for m in all.chain(scoped) {
                jobs.insert((m.to_string(), g.path.clone()), m);
            }
        }
        let jobs: Vec<((String, String), Mutation)> = jobs.into_iter().collect();
        let done = run::par_map(&jobs, run::threads(), |((_, path), m)| {
            run::run_mutant_whole(root, &inputs.pin, path, *m)
        });
        jobs.into_iter().map(|j| j.0).zip(done).collect()
    })
}

/// `m` on the scenario at `path`: the table's run, or one made now for a pair it lacks.
fn lookup<T>(m: Mutation, path: &str, read: impl FnOnce(&Wrong) -> T) -> T {
    match table().get(&(m.to_string(), path.to_string())) {
        Some(run) => read(run),
        None => {
            let (root, inputs, _) = clean();
            read(&run::run_mutant_whole(root, &inputs.pin, path, m))
        }
    }
}

/// `m` on the scenario at `path`, whole; a panic of the engine fails the calling test.
pub(super) fn wrong(m: Mutation, path: &str) -> (run::RunResult, Option<run::Failure>) {
    lookup(m, path, Clone::clone).unwrap_or_else(|| panic!("{m:?} panicked on {path}"))
}

/// What `m` on the scenario at `path` shows the mutation check (`run::run_mutant`).
pub(super) fn shown(m: Mutation, path: &str) -> run::Shown {
    lookup(m, path, |r| run::shown(r.as_ref()))
}
