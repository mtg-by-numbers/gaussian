//! The runs behind `gx-template --gaps` and `--kills` (#6485): what [`super::gaps`] and
//! [`super::kills`] read, taken from the release, the precon lists, the tracked scenarios and
//! the engine.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".

use super::face::Corpus;
use super::{Case, Expansion, Spec, Verdict, gaps, judge, kills};
use crate::dsl;
use crate::ledger::Pin;
use crate::run::engine::Mutation;
use crate::run::{self, CoreEngine, Failure, Outcome};
use gx_front::census::Schema;
use gx_front::ir::filter::CardType;
use gx_front::json::Value;
use gx_front::ogram::{self, Release};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

/// Whether wrong engines are compiled in: `--kills` needs a debug build.
pub const LIVE: bool = gx_state::mutant::LIVE;

/// The precon lists' folder: `$GX_DECKS_DIR/precons`, else `~/.cache/gaussian/decks/precons`
/// (as `tools/cover/cover.py` finds them).
pub fn precon_dir() -> Option<PathBuf> {
    match std::env::var_os("GX_DECKS_DIR") {
        Some(d) => Some(PathBuf::from(d).join("precons")),
        None => {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/gaussian/decks/precons"))
        }
    }
}

/// Every `NNN.ids.tsv` list under `dir`, in name order.
fn decks(dir: &Path) -> Vec<Vec<(u32, String)>> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".ids.tsv"))
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|t| gaps::read_deck(&t))
        .collect()
}

/// The cited ids of a case's or a scenario's text (none when it does not parse).
fn cites(text: &str) -> Vec<String> {
    dsl::parse(text)
        .map(|sc| sc.cited().into_iter().map(String::from).collect())
        .unwrap_or_default()
}

/// `--gaps`: a line of what was read, then [`gaps::table`] of the top `top` uncovered pairs.
pub fn gaps(
    corpus: &Corpus,
    files: &[PathBuf],
    expanded: &[(&Spec, Expansion)],
    top: usize,
) -> String {
    let fams = gaps::families();
    let of = |c: &[String]| gaps::of_cites(&fams, c.iter().map(String::as_str));
    let ids: Vec<&str> = corpus.ids().collect();
    let nonland = run::par_map(&ids, run::threads(), |id| {
        let l = corpus.compiled(id);
        l.is_some_and(|l| !l.card.types.contains(&CardType::Land))
    });
    let keep: BTreeSet<&str> = ids
        .iter()
        .zip(nonland)
        .filter(|p| p.1)
        .map(|p| *p.0)
        .collect();
    let mut cards = match abilities(&fams) {
        Ok(c) => c,
        Err(e) => return format!("gaps: {e}\n"),
    };
    cards.retain(|id, _| keep.contains(id.as_str()));
    let decks = precon_dir().map(|d| decks(&d)).unwrap_or_default();
    let scenarios: Vec<BTreeSet<usize>> = files
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|t| of(&cites(&t)))
        .collect();
    let cases: Vec<(String, BTreeSet<usize>)> = expanded
        .iter()
        .flat_map(|(s, ex)| {
            ex.cases
                .iter()
                .map(|c| (s.name.to_string(), of(&cites(&c.text))))
        })
        .collect();
    let inp = gaps::Input {
        cards: &cards,
        decks: &decks,
        scenarios: &scenarios,
        cases: &cases,
    };
    format!(
        "gaps: {} families; {} nonland cards of {} lowered compile; {} precon lists, {} slots; {} tracked scenarios; {} generated cases\n{}",
        fams.len(),
        keep.len(),
        ids.len(),
        decks.len(),
        decks.iter().flatten().map(|d| d.0).sum::<u32>(),
        scenarios.len(),
        cases.len(),
        gaps::table(&fams, &gaps::rank(&inp), top)
    )
}

/// Each card's abilities' families, one set per ability of each face that is in two or more, read
/// from the release's printed records with the parser's kind names (`census::Schema::ability`).
fn abilities(fams: &[gaps::Family]) -> Result<BTreeMap<String, Vec<BTreeSet<usize>>>, String> {
    let dir = ogram::default_dir().ok_or("no card data (.cards/oracle-grammar)")?;
    let rel = Release::open(&dir).map_err(|e| format!("{e:?}"))?;
    let schema = Schema::new(&rel.schema).ok_or("schema types")?;
    let mut out: BTreeMap<String, Vec<BTreeSet<usize>>> = BTreeMap::new();
    rel.faces(|r, _| {
        for a in r.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
            let mut kinds = BTreeSet::new();
            schema.ability(a, &mut kinds);
            let f = gaps::of_kinds(fams, &kinds);
            if f.len() > 1 {
                out.entry(r.oracle_id.clone()).or_default().push(f);
            }
        }
    })
    .map_err(|e| format!("{e:?}"))?;
    Ok(out)
}

/// Whether `case` differs at an `[expect]` fact on wrong engine `m` (a panic does not kill).
fn finding(case: &Case, pin: &Pin, m: Mutation) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        matches!(
            judge(case, pin, &mut CoreEngine::mutant(m)),
            Verdict::Finding(_)
        )
    }))
    .unwrap_or(false)
}

/// `--kills`: [`kills::table`] over every template, the tracked scenarios read from `root`.
pub fn kills(root: &Path, pin: &Pin, expanded: &[(&Spec, Expansion)]) -> String {
    let mut rows: Vec<(Mutation, &[&str])> = Mutation::all().collect();
    rows.extend(Mutation::scoped().map(|(m, ids, _)| (m, ids)));
    let n = run::threads();
    let mut reports = Vec::new();
    for (spec, ex) in expanded {
        let real = run::par_map(&ex.cases, n, |c| {
            judge(c, pin, &mut CoreEngine::new()) == Verdict::Pass
        });
        let passing: Vec<&Case> = ex
            .cases
            .iter()
            .zip(real)
            .filter(|p| p.1)
            .map(|p| p.0)
            .collect();
        let cited: Vec<Vec<String>> = passing.iter().map(|c| cites(&c.text)).collect();
        let tried = kills::tried(&cited, &rows, spec.wrong);
        let dead = run::par_map(&tried, n, |(m, cases)| {
            kills::first_kill(cases, |i| finding(passing[i], pin, *m)).is_some()
        });
        let killed: Vec<Mutation> = tried
            .iter()
            .zip(dead)
            .filter(|p| p.1)
            .map(|p| p.0.0)
            .collect();
        eprintln!(
            "gx-template: {}: {} of {} tried killed",
            spec.name,
            killed.len(),
            tried.len()
        );
        reports.push(kills::Report {
            template: spec.name.to_string(),
            passed: passing.len(),
            tried: tried.len(),
            killed,
            untracked: Vec::new(),
        });
    }
    let all: Vec<Mutation> = reports
        .iter()
        .flat_map(|r| r.killed.iter().copied())
        .collect();
    let caught = caught(root, pin, &rows, &all);
    for r in &mut reports {
        r.untracked = r
            .killed
            .iter()
            .filter(|m| !caught.contains(m))
            .copied()
            .collect();
    }
    kills::table(&reports)
}

/// Of `killed`, those a passing tracked scenario kills: each tried on every one, those citing one
/// of its rules first (its ids from `rows`), until one fails at an `[expect]` fact.
fn caught(
    root: &Path,
    pin: &Pin,
    rows: &[(Mutation, &[&str])],
    killed: &[Mutation],
) -> Vec<Mutation> {
    let mut all: Vec<Mutation> = Vec::new();
    for m in killed {
        if !all.contains(m) {
            all.push(*m);
        }
    }
    if all.is_empty() {
        return all;
    }
    let results = run::run_real_par(root, pin);
    let good: Vec<&run::RunResult> = results
        .iter()
        .filter(|r| r.outcome == Outcome::Pass)
        .collect();
    let cited: Vec<Vec<String>> = good.iter().map(|r| r.cites.clone()).collect();
    let tracked = run::par_map(&all, run::threads(), |m| {
        let ids: Vec<&str> = rows
            .iter()
            .filter(|r| r.0 == *m)
            .flat_map(|r| r.1.iter().copied())
            .collect();
        let kill = |i: usize| {
            run::run_mutant(root, pin, &good[i].path, *m).0 == Some(Failure::Expectation)
        };
        kills::first_kill(&kills::order(&ids, &cited), kill).is_some()
    });
    all.into_iter()
        .zip(tracked)
        .filter(|p| p.1)
        .map(|p| p.0)
        .collect()
}
