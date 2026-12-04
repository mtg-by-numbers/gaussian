//! `gx-ledger --suggest-cites` and `--titles`: the citations a scenario could
//! add, and the bare titles it could close. Pure logic; the binary runs the
//! engines and prints.

use super::{Pin, Row, Status, subrules};
use crate::run::{Failure, Outcome, RunResult};
use std::collections::BTreeSet;
use std::fmt::{Debug, Display};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A passing scenario that a mutant row's id kills on an expectation, with
/// the id uncited.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Suggestion {
    pub scenario: String,
    pub id: String,
    pub mutant: String,
}

impl Suggestion {
    /// `scenario<TAB>id<TAB>mutant`.
    pub fn line(&self) -> String {
        format!("{}\t{}\t{}", self.scenario, self.id, self.mutant)
    }
}

fn workers() -> usize {
    std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8)
}

/// Every `(scenario, id, mutant)` where a mutant whose row names `id` fails a
/// passing scenario on an expectation, the scenario does not cite `id`, and
/// `id` is in `wanted`. A mutant runs on a scenario only when its row has a
/// wanted id the scenario does not cite. Sorted and deduplicated; jobs run on
/// scoped worker threads.
pub fn suggest_cites<M: Copy + Debug + Display + Send + Sync>(
    results: &[RunResult],
    rows: &[(M, &[&str])],
    wanted: &BTreeSet<String>,
    kill: impl Fn(M, &RunResult) -> Option<Failure> + Sync,
) -> Vec<Suggestion> {
    let mut jobs: Vec<(usize, usize, Vec<&str>)> = Vec::new();
    for (si, r) in results.iter().enumerate() {
        if r.outcome != Outcome::Pass {
            continue;
        }
        for (mi, (_, ids)) in rows.iter().enumerate() {
            let open: Vec<&str> = ids
                .iter()
                .copied()
                .filter(|id| wanted.contains(*id) && !r.cites.iter().any(|c| c == id))
                .collect();
            if !open.is_empty() {
                jobs.push((si, mi, open));
            }
        }
    }
    let next = AtomicUsize::new(0);
    let found = Mutex::new(BTreeSet::new());
    std::thread::scope(|s| {
        for _ in 0..workers() {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((si, mi, open)) = jobs.get(i) else {
                        return;
                    };
                    let (m, r) = (rows[*mi].0, &results[*si]);
                    if kill(m, r) == Some(Failure::Expectation) {
                        let mut f = found.lock().expect("suggestions lock");
                        for id in open {
                            f.insert(Suggestion {
                                scenario: r.path.clone(),
                                id: (*id).to_string(),
                                mutant: m.to_string(),
                            });
                        }
                    }
                }
            });
        }
    });
    found
        .into_inner()
        .expect("suggestions lock")
        .into_iter()
        .collect()
}

/// A bare title a scenario could close by citing it plus a mutant row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    pub id: String,
    /// The subrules that follow.
    pub subrules: Vec<String>,
    /// Up to three scenarios citing those subrules, sorted.
    pub scenarios: Vec<String>,
}

impl Title {
    /// `id<TAB>subrules<TAB>scenarios`.
    pub fn line(&self) -> String {
        format!(
            "{}\t{}\t{}",
            self.id,
            self.subrules.join(","),
            self.scenarios.join(",")
        )
    }
}

/// The bare titles in CR order that are open (not follows, n/a or deferred),
/// uncited, and whose subrules are all follows, n/a or deferred with at
/// least one following.
pub fn titles(pin: &Pin, rows: &[Row]) -> Vec<Title> {
    let by_id: std::collections::BTreeMap<&str, &Row> =
        rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut out = Vec::new();
    for id in pin.ids() {
        let Some(row) = by_id.get(id.as_str()) else {
            continue;
        };
        if matches!(row.status, Status::Follows | Status::NA | Status::Deferred)
            || !row.scenarios.is_empty()
        {
            continue;
        }
        let subs = subrules(pin, id);
        if subs.is_empty() {
            continue;
        }
        let mut following = Vec::new();
        let mut scenarios = BTreeSet::new();
        let mut closable = true;
        for s in subs {
            match by_id.get(s).map(|r| (r.status, r)) {
                Some((Status::Follows, r)) => {
                    following.push(s.to_string());
                    scenarios.extend(r.scenarios.iter().cloned());
                }
                Some((Status::NA | Status::Deferred, _)) => {}
                _ => {
                    closable = false;
                    break;
                }
            }
        }
        if closable && !following.is_empty() {
            out.push(Title {
                id: id.clone(),
                subrules: following,
                scenarios: scenarios.into_iter().take(3).collect(),
            });
        }
    }
    out
}
