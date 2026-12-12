//! Duplicate rollouts in `gx-search`: report-only.
//!
//! The base policies are deterministic — `gx_policy::Fixed::reset` and
//! `Heuristic::reset` ignore their seed — so a simulation is decided by the
//! world it builds and the action it plays. With `worlds: 0` (the default) each
//! simulation gets a freshly redealt world, and that redeal is the only source
//! of variety between two simulations of one candidate: when it does not touch
//! anything the walk reads before its leaf, the two rollouts are one sample
//! counted twice.
//!
//! Measured over the eight four-seat Commander roots `tests/sim.rs` takes from
//! a real game, for the flat strategy and the tree, at the default config, at
//! `walk_cap` 8 and 32, and (the control) at one world per search — the bench's
//! fixed-world driver, where the duplicates must appear if the measure can see
//! them. Per strategy and config:
//!
//! - sims: scored simulations;
//! - distinct (candidate, leaf fingerprint) pairs, and the duplicate rate
//!   `1 - distinct / sims`, raw and with the header's RNG bytes zeroed (the
//!   revisit test's "churn": the same position reached through a different
//!   draw);
//! - distinct (candidate, leaf value vector) pairs — the leaf is the pot's
//!   `shares()`, so this is the evidence a mean is built from;
//! - the share of candidates (two or more simulations) whose every simulation
//!   ended on one leaf, by fingerprint and by value.
//!
//! What the numbers say (this file asserts nothing about them):
//!
//! - at the default, the redeal does touch what the walk reads: no two
//!   simulations of one candidate end on the same position, even with the RNG
//!   bytes masked (0.0% duplicate leaves);
//! - the leaf value still repeats: 80.6% of the flat strategy's (candidate,
//!   value) pairs and 74.6% of the tree's are duplicates (the tree's number
//!   measured with the exact gap stop and sibling children), and 57.9% of the
//!   flat candidates' every simulation lands on one value — their mean is one
//!   sample counted many times even though the positions differ;
//! - capping the walk at 8 or 32 raises the value repetition to 91-97%, and one
//!   world per search brings the position repetition back (97.0% flat, 89.5% of
//!   candidates stuck), which is the bench's 80% and what shows the measure can
//!   see a duplicate at all.
//!
//! The recorders live beside the private loops (`dup_rollouts/sim.rs` writes the
//! flat loop out; `dup_rollouts/tree/select.rs` is the tree searcher's source
//! with one method appended), because a world's store and the point a run reads
//! its leaf are private to their module. Every recorded run is compared with the
//! library searcher's `Outcome`, and the tree's recorded leaves must sum to the
//! root's backed-up value, so a recorder that drifted from the crate fails here.
//!
//! Run: `cargo test --release -p gx-search --test tests dup_rollouts:: -- --nocapture`.

gx_alloc::install!();

#[path = "dup_rollouts/roots.rs"]
mod roots;
#[path = "dup_rollouts/sim.rs"]
mod sim;
#[path = "dup_rollouts/tree.rs"]
mod tree;

pub use gx_search::{determinise, seat, sim as libsim, tree as libtree};

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use sim::{Config, Never, SEATS, SearchCtx, Settle};

/// Simulations per search: [`Config::DEFAULT`]'s budget.
const SIMS: u32 = 100;
/// What is measured: `(walk_cap, worlds, label)`. The default cap, 8 and 32,
/// and then the control — one world per search, the bench's fixed-world
/// driver, where every simulation of a candidate is the same world and so the
/// measure must find the duplicates it is looking for.
const CONFIGS: [(u32, u32, &str); 4] = [
    (256, 0, "default"),
    (8, 0, "walk_cap 8"),
    (32, 0, "walk_cap 32"),
    (256, 1, "control: one world"),
];
/// The walk cap the per-root table is printed for.
const DETAIL_CAP: u32 = 8;
/// The decision seed, as `tests/sim.rs` searches at.
const SEED: u64 = 0x5eed_12b0;

/// One simulation's evidence: the candidate it played, the leaf's value
/// vector, and the leaf store's fingerprints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// The candidate: the code's operand for the flat strategy, the root
    /// edge's semantic key for the tree.
    pub candidate: u64,
    /// The leaf's value vector, per absolute seat.
    pub value: [i64; SEATS],
    /// `fingerprint` of the leaf store.
    pub fp: u64,
    /// The same fingerprint with the header's RNG bytes zeroed.
    pub masked: u64,
}

/// Samples the store `g` the way both recorders do.
pub fn sample(g: &mut determinise::St, candidate: u64, value: [i64; SEATS]) -> Sample {
    let fp = gx_core::control::loops::fingerprint(&mut *g, &gx_prog::spell::tally::Clamp::MASKED);
    let saved = g.header.rng;
    g.header.rng = saved.map(|_| 0);
    let masked =
        gx_core::control::loops::fingerprint(&mut *g, &gx_prog::spell::tally::Clamp::MASKED);
    g.header.rng = saved;
    Sample {
        candidate,
        value,
        fp,
        masked,
    }
}

/// One candidate of one root over a run's simulations: how many there were,
/// and what they ended on.
#[derive(Default)]
struct Cand {
    sims: u32,
    raw: BTreeSet<u64>,
    masked: BTreeSet<u64>,
    values: BTreeSet<[i64; SEATS]>,
}

impl Cand {
    /// Leaves it ended on, by the key asked for.
    fn leaves(&self, masked: bool) -> usize {
        if masked {
            self.masked.len()
        } else {
            self.raw.len()
        }
    }
}

/// What one (strategy, config) run recorded.
#[derive(Default)]
struct Tally {
    sims: u64,
    /// Per (root, candidate) its simulations and their leaves: a candidate is
    /// per root, since the same code means different actions in two roots.
    cands: BTreeMap<(usize, u64), Cand>,
}

impl Tally {
    fn add(&mut self, root: usize, s: &Sample) {
        self.sims += 1;
        let c = self.cands.entry((root, s.candidate)).or_default();
        c.sims += 1;
        c.raw.insert(s.fp);
        c.masked.insert(s.masked);
        c.values.insert(s.value);
    }

    /// Distinct (candidate, leaf) pairs, with the fingerprint `masked` or not.
    fn distinct(&self, masked: bool) -> usize {
        self.cands.values().map(|c| c.leaves(masked)).sum()
    }

    /// Distinct (candidate, leaf value) pairs.
    fn distinct_values(&self) -> usize {
        self.cands.values().map(|c| c.values.len()).sum()
    }

    /// `1 - distinct / sims`, in per cent.
    fn dup(&self, distinct: usize) -> f64 {
        100.0 * (1.0 - distinct as f64 / self.sims.max(1) as f64)
    }

    /// Candidates with two or more simulations, and of those, the ones whose
    /// every simulation ended on one leaf (its mean is one sample many times):
    /// by the leaf's fingerprint, or else by the leaf's value vector.
    fn stuck(&self, by: By) -> (usize, usize) {
        let seen: Vec<&Cand> = self.cands.values().filter(|c| c.sims >= 2).collect();
        let same = seen
            .iter()
            .filter(|c| match by {
                By::Fingerprint => c.raw.len() == 1,
                By::Masked => c.masked.len() == 1,
                By::Value => c.values.len() == 1,
            })
            .count();
        (same, seen.len())
    }
}

/// Which key a share is counted by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    Fingerprint,
    Masked,
    Value,
}

/// One row of the report: a strategy at one config, over every root.
struct Row {
    strategy: String,
    cap: u32,
    worlds: u32,
    t: Tally,
}

impl Row {
    /// The config, as the table prints it.
    fn cfg(&self) -> String {
        match self.worlds {
            0 => format!("cap {}", self.cap),
            w => format!("cap {}, {w} world", self.cap),
        }
    }

    fn print(&self, out: &mut String) {
        let t = &self.t;
        let (raw, masked, values) = (t.distinct(false), t.distinct(true), t.distinct_values());
        let (same, cands) = t.stuck(By::Fingerprint);
        let (same_masked, _) = t.stuck(By::Masked);
        let (same_value, _) = t.stuck(By::Value);
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {:.1}% | {:.1}% | {} | {:.1}% | {} | {:.1}% | {:.1}% | {:.1}% |",
            self.strategy,
            self.cfg(),
            t.sims,
            raw,
            t.dup(raw),
            t.dup(masked),
            values,
            t.dup(values),
            cands,
            pct(same, cands),
            pct(same_masked, cands),
            pct(same_value, cands),
        );
    }
}

/// One root's line of the per-root table.
struct Line {
    strategy: &'static str,
    label: String,
    sims: u64,
    distinct: usize,
    values: usize,
}

impl Line {
    /// A root's line from the samples it recorded.
    fn of(strategy: &'static str, label: &str, samples: &[Sample]) -> Self {
        let mut per: BTreeMap<u64, Leaves> = BTreeMap::new();
        for s in samples {
            let e = per.entry(s.candidate).or_default();
            e.fp.insert(s.fp);
            e.value.insert(s.value);
        }
        Self {
            strategy,
            label: label.to_owned(),
            sims: samples.len() as u64,
            distinct: per.values().map(|l| l.fp.len()).sum(),
            values: per.values().map(|l| l.value.len()).sum(),
        }
    }
}

/// One root's leaves: the fingerprint each (candidate, leaf) pair has, and the
/// value each (candidate, leaf) pair ends on.
#[derive(Default)]
struct Leaves {
    fp: BTreeSet<u64>,
    value: BTreeSet<[i64; SEATS]>,
}

fn pct(a: usize, b: usize) -> f64 {
    100.0 * a as f64 / b.max(1) as f64
}

fn dup(n: u64, distinct: usize) -> f64 {
    100.0 * (1.0 - distinct as f64 / n.max(1) as f64)
}

/// A duplicate rate, or `n/a` where the search scored nothing.
fn fmt_dup(n: u64, distinct: usize) -> String {
    if n == 0 {
        "n/a".to_owned()
    } else {
        format!("{:.1}%", dup(n, distinct))
    }
}

/// One config's samples: both strategies over every root, and the per-root
/// lines the detail table prints.
struct Run {
    flat: Tally,
    tree: Tally,
    flat_lines: Vec<Line>,
    tree_lines: Vec<Line>,
    compared: usize,
}

/// Both strategies over every root at one config, each recorded run compared
/// with the library searcher's.
fn measure(fx: &roots::Fixture, cfg: &Config) -> Run {
    let program = fx.program();
    let mut flat = sim::Flat::new();
    let mut tree = tree::Searcher::new(program);
    let mut lib_flat = libsim::flat::Searcher::new(program);
    // The recorder is frozen at the search without a base prior: the library
    // side writes the share 0 explicitly (the default is 0.7, D31).
    let mut off = gx_search::eval::Spec::DEFAULT;
    off.set_prior_base(Some(0), Some(0));
    let mut lib_tree = libtree::Searcher::new(program).with_eval(off.resolve());
    let mut run = Run {
        flat: Tally::default(),
        tree: Tally::default(),
        flat_lines: Vec::new(),
        tree_lines: Vec::new(),
        compared: 0,
    };
    for (i, r) in fx.roots.iter().enumerate() {
        let cx = SearchCtx { seed: SEED };
        // The recorders' root and the library's, over the same position.
        let root = || sim::Root::new(&r.g, &r.d, program, r.dec, &r.codes);
        let lib_root = || libsim::Root::new(&r.g, &r.d, program, r.dec, &r.codes);

        let mut samples = Vec::new();
        let mine = flat.run(&root(), program, &cx, cfg, &mut Never, &mut |s| {
            samples.push(s)
        });
        let theirs = lib_flat.run(&lib_root(), &cx, cfg, &mut Never);
        assert_eq!(
            mine, theirs,
            "{}: the flat recorder moved the search",
            r.label
        );
        assert_eq!(
            samples.len() as u32,
            mine.scored.iter().sum::<u32>(),
            "{}: the recorder missed a scored simulation",
            r.label
        );
        run.flat_lines
            .push(Line::of("flat", r.label.as_str(), &samples));
        samples.iter().for_each(|s| run.flat.add(i, s));
        run.compared += 1;

        let mut samples = Vec::new();
        let mine = tree.run_rec(&root(), &cx, cfg, &mut Never, &mut |s| samples.push(s));
        let theirs = lib_tree.run(&lib_root(), &cx, cfg, &mut Never);
        assert_eq!(
            mine, theirs,
            "{}: the tree recorder moved the search",
            r.label
        );
        assert_eq!(
            samples.len() as u32,
            mine.scored,
            "{}: the recorder missed a scored simulation",
            r.label
        );
        // A max-n backup adds each leaf's vector to the root, so the recorded
        // leaves are the scored ones only if they sum to the root's value.
        let summed: [i64; SEATS] = samples.iter().fold([0; SEATS], |mut acc, s| {
            for (a, x) in acc.iter_mut().zip(s.value) {
                *a += x;
            }
            acc
        });
        assert_eq!(
            summed, mine.root_value,
            "{}: the recorded leaves are not the backed-up ones",
            r.label
        );
        run.tree_lines
            .push(Line::of("tree", r.label.as_str(), &samples));
        samples.iter().for_each(|s| run.tree.add(i, s));
        run.compared += 1;
    }
    assert!(run.flat.sims > 0 && run.tree.sims > 0, "no simulation");
    run
}

#[test]
fn duplicate_rollouts() {
    let Some(fx) = roots::build() else {
        return;
    };
    assert!(!fx.roots.is_empty(), "no root");
    let mut rows: Vec<Row> = Vec::new();
    let mut detail: Vec<Line> = Vec::new();
    let mut compared = 0usize;
    for (cap, worlds, label) in CONFIGS {
        let cfg = Config {
            sims: SIMS,
            worlds,
            walk_cap: cap,
            // The recorders mirror the unsettled walk without resume
            // (SRCH-FLIP2 moved leaf_settle; #4175 moved node_cache).
            leaf_settle: Settle::None,
            node_cache: 0,
            ..Config::DEFAULT
        };
        let run = measure(&fx, &cfg);
        compared += run.compared;
        for (strategy, t) in [("flat", run.flat), ("tree", run.tree)] {
            rows.push(Row {
                strategy: format!("{strategy} ({label})"),
                cap,
                worlds,
                t,
            });
        }
        if cap == DETAIL_CAP && worlds == 0 {
            detail.extend(run.flat_lines);
            detail.extend(run.tree_lines);
        }
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n### duplicate rollouts: {} roots, {SIMS} simulations per search, seed {SEED:#x}",
        fx.roots.len()
    );
    let _ = writeln!(
        out,
        "\ncandidate: the code's operand (flat), the root edge's semantic key (tree); \
         `control: one world` is the bench's fixed-world driver, where a candidate's \
         simulations are one world and must repeat.\n"
    );
    let _ = writeln!(
        out,
        "| strategy | config | sims | distinct (cand, leaf) | dup | dup (rng masked) | distinct (cand, value) | dup (value) | candidates (2+ sims) | all-identical leaf | all-identical leaf (rng masked) | all-identical value |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|---|---|---|");
    for row in &rows {
        row.print(&mut out);
    }
    let _ = writeln!(
        out,
        "\n{compared} runs compared with the library searcher (`Outcome` for `Outcome`): no difference."
    );
    let _ = writeln!(
        out,
        "\n### per root, walk_cap {DETAIL_CAP}\n\n| strategy | root | sims | distinct (cand, leaf) | dup | dup (value) |\n|---|---|---|---|---|---|"
    );
    for line in &detail {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            line.strategy,
            line.label,
            line.sims,
            line.distinct,
            fmt_dup(line.sims, line.distinct),
            fmt_dup(line.sims, line.values)
        );
    }
    for strategy in ["flat", "tree"] {
        let idle = detail
            .iter()
            .filter(|l| l.strategy == strategy && l.sims == 0)
            .count();
        if idle > 0 {
            let _ = writeln!(
                out,
                "\n{strategy}: {idle} of {} roots scored nothing at walk_cap {DETAIL_CAP} \
                 (no simulation, or the tree's candidates collapse to one key).",
                fx.roots.len()
            );
        }
    }
    println!("{out}");
}
