//! Batch selection, evaluation, and `GX_MEMBER_FAIL` verdict logic for `member_check` (#7692).

use super::*;

/// Whether an environment flag value is truthy (set, non-empty, and not `"0"`).
pub(super) fn is_truthy(val: Option<&std::ffi::OsStr>) -> bool {
    val.is_some_and(|v| !v.is_empty() && v != "0")
}

/// Resolves `GX_MEMBER_IDS` against `fail` (`GX_MEMBER_FAIL`).
///
/// With `fail == true`, an unset or empty `GX_MEMBER_IDS` fails instead of printing `SKIP` and
/// passing. With `fail == false` (plain `cargo test`), returns `Ok(None)` to skip cleanly.
pub(super) fn require_ids(ids: Option<&str>, fail: bool) -> Result<Option<String>, String> {
    match ids.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => Ok(Some(v.to_owned())),
        None if fail => Err(format!(
            "member check failed: {FAIL} is set but {IDS} is unset or empty (0 cards checked)"
        )),
        None => Ok(None),
    }
}

/// How target ids are specified for a `member_check` run.
pub(super) enum IdsMode<'a> {
    /// All lowerable pool cards (`--all` and `--new`), optionally filtered by `skip`.
    All(&'a [String]),
    /// Explicitly asked ids or prefixes (`--ids <file>`).
    Explicit(&'a [String]),
}

/// Resolves `(asked_explicit, wanted)` after removing `skip`.
pub(super) fn resolve_wanted(mode: IdsMode<'_>, skip: &BTreeSet<String>) -> (bool, BTreeSet<String>) {
    let (asked_explicit, raw) = match mode {
        IdsMode::All(ids) => (false, ids),
        IdsMode::Explicit(ids) => (true, ids),
    };
    let wanted = raw
        .iter()
        .filter(|id| !skip.contains(id.as_str()))
        .cloned()
        .collect();
    (asked_explicit, wanted)
}

/// Collects matching pool faces and observed member values from a stream of [`FaceRec`]s.
pub(super) struct Collector<'a> {
    wanted: &'a BTreeSet<String>,
    short: Vec<&'a String>,
    faces: BTreeMap<String, Vec<FaceRec>>,
    seen: Seen,
}

impl<'a> Collector<'a> {
    pub(super) fn new(wanted: &'a BTreeSet<String>) -> Self {
        let short = wanted.iter().filter(|w| w.len() < 36).collect();
        Self {
            wanted,
            short,
            faces: BTreeMap::new(),
            seen: Seen::new(),
        }
    }

    pub(super) fn push(&mut self, r: &FaceRec) {
        if !r.pool {
            return;
        }
        collect(&r.card, "", &mut self.seen);
        if self.wanted.contains(&r.oracle_id)
            || self.short.iter().any(|w| r.oracle_id.starts_with(w.as_str()))
        {
            self.faces
                .entry(r.oracle_id.clone())
                .or_default()
                .push(r.clone());
        }
    }

    /// Returns `(matched_cards, missing_wanted_ids, seen)`.
    pub(super) fn finish(self) -> (Vec<Vec<FaceRec>>, Vec<String>, Seen) {
        let missing = self
            .wanted
            .iter()
            .filter(|w| {
                if w.len() < 36 {
                    !self.faces.keys().any(|id| id.starts_with(w.as_str()))
                } else {
                    !self.faces.contains_key(w.as_str())
                }
            })
            .cloned()
            .collect();
        (self.faces.into_values().collect(), missing, self.seen)
    }
}

/// Runtime options for [`evaluate_batch`].
pub(super) struct RunConfig {
    pub(super) asked_explicit: bool,
    pub(super) fail: bool,
    pub(super) threads: usize,
}

/// Summary of a `member_check` batch run.
pub(super) struct RunSummary {
    pub(super) found_cards: usize,
    pub(super) compiled: usize,
    pub(super) tried: usize,
    pub(super) quiet: usize,
    pub(super) missing: Vec<String>,
    pub(super) refused: Vec<String>,
    pub(super) held: Vec<Found>,
    pub(super) shapes: BTreeMap<String, usize>,
}

/// Verdict of a `member_check` run when `GX_MEMBER_FAIL` is active.
///
/// With `fail == true`, fails when any reported finding remains, when an explicitly asked id is
/// not in the release, when an explicitly asked card does not compile, or when 0 cards were
/// checked (including in `--new` mode).
pub(super) fn check_verdict(
    fail: bool,
    asked_explicit: bool,
    findings: usize,
    missing: &[String],
    refused: &[String],
    compiled: usize,
) -> Result<(), String> {
    if !fail {
        return Ok(());
    }
    let mut reasons = Vec::new();
    if findings > 0 {
        reasons.push(format!("found {findings} findings"));
    }
    if asked_explicit && !missing.is_empty() {
        reasons.push(format!(
            "{} asked id(s) not in release: {}",
            missing.len(),
            missing.join(" ")
        ));
    }
    if asked_explicit && !refused.is_empty() {
        reasons.push(format!(
            "{} asked card(s) do not compile: {}",
            refused.len(),
            refused.join(" ")
        ));
    }
    if compiled == 0 {
        reasons.push("0 cards checked".to_owned());
    }
    if reasons.is_empty() {
        Ok(())
    } else {
        Err(format!("member check failed: {}", reasons.join("; ")))
    }
}

/// Evaluates `faces` across worker threads and returns the summary alongside the `GX_MEMBER_FAIL`
/// verdict.
pub(super) fn evaluate_batch<F>(
    faces: &[Vec<FaceRec>],
    seen: &Seen,
    missing: Vec<String>,
    cfg: RunConfig,
    check_card: F,
) -> (RunSummary, Result<(), String>)
where
    F: Fn(Vec<FaceRec>, &Seen) -> Option<(Vec<Found>, usize, usize)> + Sync,
{
    let workers = cfg.threads.max(1);
    let (next, compiled, tried, quiet) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    );
    let (shapes, refused, held) = (
        Mutex::new(BTreeMap::<String, usize>::new()),
        Mutex::new(Vec::new()),
        Mutex::new(Vec::new()),
    );
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| {
                while let Some(recs) = faces.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut recs = recs.clone();
                    recs.sort_by_key(|r| r.face_index);
                    let id = recs[0].oracle_id.clone();
                    let Some((out, n, q)) = check_card(recs, seen) else {
                        refused.lock().expect("no panic under the lock").push(id);
                        continue;
                    };
                    quiet.fetch_add(q, Ordering::Relaxed);
                    for f in &out {
                        let key = format!("{} {}", f.class, f.path);
                        *shapes
                            .lock()
                            .expect("no panic under the lock")
                            .entry(key)
                            .or_default() += 1;
                    }
                    tried.fetch_add(n, Ordering::Relaxed);
                    let done = compiled.fetch_add(1, Ordering::Relaxed) + 1;
                    if cfg.fail {
                        held.lock().expect("no panic under the lock").extend(out);
                    } else if !out.is_empty() {
                        let lines: Vec<&str> = out.iter().map(|f| f.line.as_str()).collect();
                        println!("{}", lines.join("\n"));
                    }
                    if done % 500 == 0 {
                        println!("member check: {done} cards");
                    }
                }
            });
        }
    });
    let mut refused = refused.into_inner().expect("no panic under the lock");
    refused.sort();
    let held = held.into_inner().expect("no panic under the lock");
    let shapes = shapes.into_inner().expect("no panic under the lock");
    let compiled = compiled.into_inner();
    let verdict = check_verdict(
        cfg.fail,
        cfg.asked_explicit,
        held.len(),
        &missing,
        &refused,
        compiled,
    );
    let summary = RunSummary {
        found_cards: faces.len(),
        compiled,
        tried: tried.into_inner(),
        quiet: quiet.into_inner(),
        missing,
        refused,
        held,
        shapes,
    };
    (summary, verdict)
}
