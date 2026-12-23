//! `gx-ledger --alike`: wrong engines that are copies of one another.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md) (One id per kill).
//!
//! One kill counts for one id, so a wrong engine renamed and credited for a new id
//! would get round the rule. Two wrong engines are **alike** when they fail the same
//! scenarios and, in each, the same first `[expect]` fact with the same value read,
//! over the scenarios either of them is run on. That is a suspicion, not proof: two
//! different mistakes can show one fact. The pure part is here; the runs are the
//! caller's.

use super::Pin;
use crate::run::{self, RunResult, engine::Mutation};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One wrong engine: its name, the CR ids its rows name, and every scenario it was
/// run on, with the first differing `[expect]` fact when it failed on one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wrong {
    pub name: String,
    pub ids: Vec<String>,
    /// Scenario path to the first differing fact (`None`: it did not fail on one).
    pub ran: BTreeMap<String, Option<String>>,
}

/// Wrong engines alike by pair, grouped: the members (indexes into the input, in
/// order) joined by any alike pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub members: Vec<usize>,
    /// The alike pairs inside the group.
    pub pairs: Vec<(usize, usize)>,
    /// How many scenarios the group's first pair fails.
    pub fails: usize,
    /// The first scenario the group's first pair fails and the fact it differs on.
    pub first: (String, String),
}

/// Whether `a` and `b` agree on every scenario either was run on, and fail at least one.
fn agree(a: &Wrong, b: &Wrong) -> Option<usize> {
    let paths: BTreeSet<&String> = a.ran.keys().chain(b.ran.keys()).collect();
    let mut fails = 0;
    for p in paths {
        let (x, y) = (a.ran.get(p)?, b.ran.get(p)?);
        if x != y {
            return None;
        }
        fails += usize::from(x.is_some());
    }
    (fails > 0).then_some(fails)
}

/// The pairs that already fail one scenario on the same fact and agree on every
/// scenario both were run on.
fn candidates(wrongs: &[Wrong]) -> Vec<(usize, usize)> {
    let mut by_fact: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (i, w) in wrongs.iter().enumerate() {
        for (p, f) in &w.ran {
            if let Some(f) = f {
                by_fact.entry((p, f)).or_default().push(i);
            }
        }
    }
    let mut cands: BTreeSet<(usize, usize)> = BTreeSet::new();
    for v in by_fact.values() {
        for (k, &i) in v.iter().enumerate() {
            cands.extend(v[k + 1..].iter().map(|&j| (i, j)));
        }
    }
    cands
        .into_iter()
        .filter(|&(i, j)| {
            wrongs[i]
                .ran
                .iter()
                .all(|(p, f)| wrongs[j].ran.get(p).is_none_or(|g| g == f))
        })
        .collect()
}

/// Runs each of the two on the scenarios only the other was run on.
fn cross_run(
    wrongs: &mut [Wrong],
    (i, j): (usize, usize),
    run: &mut impl FnMut(&str, &str) -> Option<String>,
) {
    for (from, to) in [(i, j), (j, i)] {
        let missing: Vec<String> = wrongs[from]
            .ran
            .keys()
            .filter(|p| !wrongs[to].ran.contains_key(*p))
            .cloned()
            .collect();
        let name = wrongs[to].name.clone();
        for p in missing {
            let f = run(&name, &p);
            wrongs[to].ran.insert(p, f);
        }
    }
}

/// Joins alike pairs into groups, largest first (then by first name).
pub fn group(wrongs: &[Wrong], pairs: &[((usize, usize), usize)]) -> Vec<Group> {
    let mut root: Vec<usize> = (0..wrongs.len()).collect();
    fn top(root: &[usize], mut i: usize) -> usize {
        while root[i] != i {
            i = root[i];
        }
        i
    }
    for &((i, j), _) in pairs {
        let (a, b) = (top(&root, i), top(&root, j));
        root[a.max(b)] = a.min(b);
    }
    let mut groups: BTreeMap<usize, Group> = BTreeMap::new();
    for &((i, j), n) in pairs {
        let g = groups.entry(top(&root, i)).or_insert_with(|| Group {
            members: Vec::new(),
            pairs: Vec::new(),
            fails: n,
            first: wrongs[i]
                .ran
                .iter()
                .find_map(|(p, f)| f.as_ref().map(|f| (p.clone(), f.clone())))
                .unwrap_or_default(),
        });
        g.pairs.push((i, j));
        for m in [i, j] {
            if !g.members.contains(&m) {
                g.members.push(m);
            }
        }
    }
    let mut out: Vec<Group> = groups.into_values().collect();
    for g in &mut out {
        g.members.sort_unstable();
    }
    out.sort_by(|a, b| {
        b.members
            .len()
            .cmp(&a.members.len())
            .then_with(|| wrongs[a.members[0]].name.cmp(&wrongs[b.members[0]].name))
    });
    out
}

/// Finds the alike groups, largest first. `run(wrong, path)` runs one wrong engine
/// on one scenario (the caller's runner), for the scenarios a candidate pair does
/// not share; it is called once per wrong engine and scenario of a pair.
///
/// A pair is a candidate when the two already fail one shared scenario on the same
/// fact and agree on every shared scenario; each of the two is then run on the
/// other's scenarios, and no more than that, before the pair is judged.
pub fn find(wrongs: &mut [Wrong], run: impl FnMut(&str, &str) -> Option<String>) -> Vec<Group> {
    let pairs = pairs(wrongs, run);
    group(wrongs, &pairs)
}

/// An alike pair (indexes into the wrong engines) and the scenarios it fails.
pub type Pair = ((usize, usize), usize);

/// The alike pairs, judged as [`find`] does, before they are joined into groups.
pub fn pairs(wrongs: &mut [Wrong], mut run: impl FnMut(&str, &str) -> Option<String>) -> Vec<Pair> {
    let mut pairs = Vec::new();
    for c in candidates(wrongs) {
        cross_run(wrongs, c, &mut run);
        if let Some(n) = agree(&wrongs[c.0], &wrongs[c.1]) {
            pairs.push((c, n));
        }
    }
    pairs
}

/// [`pairs`] with its runs spread over `n` threads, and the same pairs: a first
/// pass over a copy lists the runs `pairs` would make (which scenarios a run
/// still lacks does not depend on its facts), they run in parallel, and `pairs`
/// then reads the facts back, judging in its own order.
pub fn pairs_par(
    wrongs: &mut [Wrong],
    n: usize,
    run: impl Fn(&str, &str) -> Option<String> + Sync,
) -> Vec<Pair> {
    let mut jobs: Vec<(String, String)> = Vec::new();
    pairs(&mut wrongs.to_vec(), |w, p| {
        jobs.push((w.into(), p.into()));
        None
    });
    let facts = crate::run::par_map(&jobs, n, |(w, p)| run(w, p));
    let done: BTreeMap<(String, String), Option<String>> = jobs.into_iter().zip(facts).collect();
    pairs(wrongs, |w, p| done[&(w.to_string(), p.to_string())].clone())
}

/// The pairs of [`pairs_par`], found with fewer runs: a pair is dropped at the first
/// scenario its two wrong engines differ on, where [`pairs_par`] runs both on every
/// scenario of the other first. Which scenarios judge a pair does not depend on a
/// fact, so a dry pass of [`pairs`] lists them; an alike pair still runs them all.
/// `wrongs` gains the runs that were made.
pub fn pairs_stopping(
    wrongs: &mut [Wrong],
    n: usize,
    run: impl Fn(&str, &str) -> Option<String> + Sync,
) -> Vec<Pair> {
    let mut dry = wrongs.to_vec();
    let judged: Vec<((usize, usize), Vec<String>)> = candidates(wrongs)
        .into_iter()
        .map(|c| {
            cross_run(&mut dry, c, &mut |_, _| None);
            let both: BTreeSet<&String> = dry[c.0].ran.keys().chain(dry[c.1].ran.keys()).collect();
            // A scenario one of the two is known to fail is where they likely differ.
            let known = |p: &str| {
                [c.0, c.1]
                    .iter()
                    .any(|&i| matches!(wrongs[i].ran.get(p), Some(Some(_))))
            };
            let mut paths: Vec<String> = both.into_iter().cloned().collect();
            paths.sort_by_key(|p| !known(p));
            (c, paths)
        })
        .collect();
    type Cell = std::sync::Arc<std::sync::OnceLock<Option<String>>>;
    let made: std::sync::Mutex<BTreeMap<(usize, String), Cell>> = Default::default();
    let fact = |i: usize, p: &String| -> Option<String> {
        if let Some(f) = wrongs[i].ran.get(p) {
            return f.clone();
        }
        let cell = {
            let mut made = made.lock().expect("no run panics here");
            made.entry((i, p.clone())).or_default().clone()
        };
        cell.get_or_init(|| run(&wrongs[i].name, p)).clone()
    };
    let found = crate::run::par_map(&judged, n, |((i, j), paths)| {
        let mut fails = 0;
        for p in paths {
            let x = fact(*i, p);
            if x != fact(*j, p) {
                return None;
            }
            fails += usize::from(x.is_some());
        }
        (fails > 0).then_some(((*i, *j), fails))
    });
    for ((i, p), cell) in made.into_inner().expect("no run panics here") {
        if let Some(f) = cell.get() {
            wrongs[i].ran.insert(p, f.clone());
        }
    }
    found.into_iter().flatten().collect()
}

/// One report line per group: size, scenarios failed, then the first failed scenario and fact, then each member with its ids.
pub fn lines(wrongs: &[Wrong], groups: &[Group]) -> Vec<String> {
    groups
        .iter()
        .map(|g| {
            let who: Vec<String> = g
                .members
                .iter()
                .map(|&m| format!("{} [{}]", wrongs[m].name, wrongs[m].ids.join(" ")))
                .collect();
            format!(
                "{}\t{}\t{}\t{}\t{}",
                g.members.len(),
                g.fails,
                g.first.0,
                g.first.1,
                who.join("\t")
            )
        })
        .collect()
}

/// Builds the wrong engines from the runs a mutation check made: `rows` gives each
/// wrong engine's ids (merged by name), `runs` every `(name, path, fact)` it saw.
pub fn collect(
    rows: impl IntoIterator<Item = (String, Vec<String>)>,
    runs: impl IntoIterator<Item = (String, String, Option<String>)>,
) -> Vec<Wrong> {
    let mut by: BTreeMap<String, Wrong> = BTreeMap::new();
    for (name, ids) in rows {
        let w = by.entry(name.clone()).or_insert_with(|| Wrong {
            name,
            ..Wrong::default()
        });
        for id in ids {
            if !w.ids.contains(&id) {
                w.ids.push(id);
            }
        }
    }
    for (name, path, fact) in runs {
        if let Some(w) = by.get_mut(&name) {
            let e = w.ran.entry(path).or_insert(None);
            *e = e.take().or(fact);
        }
    }
    by.into_values().filter(|w| !w.ran.is_empty()).collect()
}

/// One line of `scenarios/alike.txt`: two wrong engines judged to be two mistakes
/// that show one fact, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// The two names, in name order.
    pub names: (String, String),
    pub reason: String,
    /// `file:line`.
    pub at: String,
}

/// Parses `scenarios/alike.txt`: `NAME NAME reason` per line, `#` comments. A line
/// with no reason, one that names a wrong engine twice and a pair listed twice are
/// problems naming `file:N`.
pub fn parse_listed(text: &str, file: &str) -> (Vec<Listed>, Vec<String>) {
    let (mut out, mut problems): (Vec<Listed>, Vec<String>) = (Vec::new(), Vec::new());
    for (n, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let at = format!("{file}:{}", n + 1);
        let mut w = l.splitn(3, char::is_whitespace);
        let (a, b) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
        let reason = w.next().unwrap_or("").trim();
        if b.is_empty() || a == b {
            problems.push(format!("{at}: want two different names and a reason"));
        } else if reason.is_empty() {
            problems.push(format!("{at}: {a} {b} needs a reason"));
        } else {
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            let names = (a.to_string(), b.to_string());
            if out.iter().any(|x| x.names == names) {
                problems.push(format!("{at}: {a} {b} listed twice"));
            } else {
                out.push(Listed {
                    names,
                    reason: reason.into(),
                    at,
                });
            }
        }
    }
    (out, problems)
}

/// Judges the alike pairs against the list: the groups the unlisted pairs join (for
/// [`lines`]) and a problem for every listed line whose pair is no longer alike (a
/// name that is gone, or two that now differ).
pub fn unlisted(wrongs: &[Wrong], pairs: &[Pair], listed: &[Listed]) -> (Vec<Group>, Vec<String>) {
    let key = |&((i, j), _): &Pair| {
        let (a, b) = (wrongs[i].name.clone(), wrongs[j].name.clone());
        if a < b { (a, b) } else { (b, a) }
    };
    let alike: BTreeSet<(String, String)> = pairs.iter().map(key).collect();
    let stale = listed
        .iter()
        .filter(|l| !alike.contains(&l.names))
        .map(|l| {
            let gone = [&l.names.0, &l.names.1]
                .into_iter()
                .any(|n| !wrongs.iter().any(|w| &w.name == n));
            let why = if gone {
                "a wrong engine of that name is gone"
            } else {
                "they are no longer alike"
            };
            format!(
                "{}: {} {}: {why}; remove the line",
                l.at, l.names.0, l.names.1
            )
        })
        .collect();
    let open: Vec<Pair> = pairs
        .iter()
        .filter(|p| !listed.iter().any(|l| l.names == key(p)))
        .copied()
        .collect();
    (group(wrongs, &open), stale)
}

/// Runs the mutation check over `results` (the clean corpus run) and finds the alike
/// pairs: every wrong engine's runs, then each candidate pair on one another's
/// scenarios. Needs a debug build (engine points live). Both `gx-ledger --alike` and the
/// `corpus::alike` test read it.
pub fn scan(root: &Path, pin: &Pin, results: &[RunResult]) -> (Vec<Wrong>, Vec<Pair>) {
    scan_with(results, |m, p| run::run_mutant(root, pin, p, m))
}

/// [`scan`] with the runs made by `run` (a wrong engine and a scenario path).
pub fn scan_with(
    results: &[RunResult],
    run: impl Fn(Mutation, &str) -> run::Shown + Sync,
) -> (Vec<Wrong>, Vec<Pair>) {
    let mut seen = Vec::new();
    let mut sink = |m: Mutation, p: &str, f| seen.push((m.to_string(), p.to_string(), f));
    run::prove_recording_with(results.to_vec(), &mut sink, &run);
    let rows = Mutation::all()
        .chain(Mutation::scoped().map(|(m, ids, _)| (m, ids)))
        .map(|(m, ids)| {
            (
                m.to_string(),
                ids.iter().map(|s| (*s).to_string()).collect(),
            )
        });
    let mut wrongs = collect(rows, seen);
    let pairs = pairs_stopping(&mut wrongs, run::threads(), |name, path| {
        run(Mutation::by_name(name)?, path).1
    });
    (wrongs, pairs)
}

/// `scenarios/alike.txt`, parsed; a missing file is a problem.
pub fn read_listed(root: &Path) -> (Vec<Listed>, Vec<String>) {
    match std::fs::read_to_string(root.join(FILE)) {
        Ok(t) => parse_listed(&t, FILE),
        Err(e) => (Vec::new(), vec![format!("{FILE}: {e}")]),
    }
}

/// The list of pairs judged to be two mistakes (beside the ledger's other lists).
pub const FILE: &str = "scenarios/alike.txt";
