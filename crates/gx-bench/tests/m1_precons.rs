//! Milestone M1 verdict: four real preconstructed Commander deck lists link into
//! one program without stand-ins, pass the Commander deck check (CR 903.5a,
//! 903.5b, 903.5c), and play eight four-seat games to the end (CR 104) with zero
//! stalls, zero armed allocations and deterministic replay.
//!
//! Run the verdict (needs the pinned card release; the deck lists are embedded):
//!
//! ```sh
//! GX_ORACLE_REQUIRE=1 cargo test -p gx-bench --test tests m1_precons:: -- --nocapture 2>&1 | grep '^M1'
//! ```
//!
//! Prints counts and refusal kinds only; never prints a card name.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Section};
use gx_bench::real_cmdr::playable::{SeedRun, play};
use gx_prog::format::{FORMATS, FormatId};

#[path = "m1_precons/floors.rs"]
mod floors;

/// The four committed M1 deck lists, embedded so the tests read no path at run
/// time (a Bazel sandbox holds only declared inputs; BUILD.bazel lists these as
/// compile data). Numbers only, never card or deck names.
const LISTS: [(&str, &str); 4] = [
    ("001", include_str!("m1/001.ids.tsv")),
    ("002", include_str!("m1/002.ids.tsv")),
    ("004", include_str!("m1/004.ids.tsv")),
    ("005", include_str!("m1/005.ids.tsv")),
];
/// The four committed M3 deck lists, embedded and printed by `m1_progress`
/// under `plus-<stem>` (held to the floors there; ignored by
/// `tools/site/roadmap_sources.py`).
const PLUS_LISTS: [(&str, &str); 4] = [
    ("093", include_str!("m1/093.ids.tsv")),
    ("094", include_str!("m1/094.ids.tsv")),
    ("095", include_str!("m1/095.ids.tsv")),
    ("096", include_str!("m1/096.ids.tsv")),
];
/// The four substituted deck list stems written by `tools/decks/subs.py`.
const SUB_LISTS: [&str; 4] = ["001-sub", "002-sub", "004-sub", "005-sub"];
/// The M1 floors (roadmap F4): per list, the Oracle ids that compiled and were
/// blocked at the pins workflow's last re-pin; `m1_progress` holds a run to them
/// (`floors`).
const FLOORS: &str = include_str!("m1/m1.floors");
const SEEDS: [u64; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const TURNS: u32 = 240;
const NO_SUB_LISTS: &str = "no substituted lists: set GX_SUBS_DIR";

fn pool() -> Option<&'static Pool> {
    static POOL: OnceLock<Option<Pool>> = OnceLock::new();
    POOL.get_or_init(|| match Pool::load() {
        Ok(pool) => Some(pool),
        Err(Missing::Absent) => None,
        Err(Missing::Broken(e)) => panic!("{e}"),
    })
    .as_ref()
}

fn has_all_lists(dir: &Path, stems: &[&str]) -> bool {
    stems
        .iter()
        .all(|stem| dir.join(format!("{stem}.ids.tsv")).is_file())
}

fn sub_lists_dir() -> Option<PathBuf> {
    let committed = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m1/sub");
    if has_all_lists(&committed, &SUB_LISTS) {
        return Some(committed);
    }
    std::env::var_os("GX_SUBS_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn list_from_tsv(text: &str) -> List {
    let mut list = List::default();
    for (count, id, section) in names::ids_tsv(text) {
        match section {
            Section::Commander => {
                let copies = count.min(link::MAX_DECK + 1) as usize;
                list.commanders.extend(core::iter::repeat_n(id, copies));
            }
            Section::Main => list.main.push((id, count)),
        }
    }
    list
}

fn embedded_lists(entries: &[(&str, &str)]) -> Vec<List> {
    entries.iter().map(|&(_, text)| list_from_tsv(text)).collect()
}

fn load_lists_in(dir: &Path, stems: &[&str]) -> Result<Vec<List>, String> {
    let mut out = Vec::with_capacity(stems.len());
    for stem in stems {
        let path = dir.join(format!("{stem}.ids.tsv"));
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(list_from_tsv(&text));
    }
    Ok(out)
}

fn swaps_in_tsv(text: &str) -> usize {
    text.lines()
        .skip(1)
        .filter(|line| !line.trim().is_empty())
        .count()
}

fn count_swaps(dir: &Path, stems: &[&str]) -> Option<usize> {
    let mut total = 0usize;
    for stem in stems {
        let path = dir.join(format!("{stem}.swaps.tsv"));
        let text = std::fs::read_to_string(&path).ok()?;
        total += swaps_in_tsv(&text);
    }
    Some(total)
}

fn format_refused(r: &link::Refused) -> String {
    let mut reasons: Vec<(&str, usize)> =
        r.by_reason.iter().map(|(k, &n)| (k.as_str(), n)).collect();
    reasons.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let top: Vec<String> = reasons
        .iter()
        .take(8)
        .map(|(k, n)| format!("{k}={n}"))
        .collect();
    format!(
        "{} cards blocked by {} refusal kinds; most: {}",
        r.cards.len(),
        r.by_reason.len(),
        top.join(" ")
    )
}

fn check_decks(linked: &link::Linked, lists: &[List], stems: &[&str]) -> Result<(), String> {
    let format = &FORMATS[FormatId::Commander as usize];
    for (k, list) in lists.iter().enumerate() {
        let stem = stems.get(k).copied().unwrap_or("?");
        if list.commanders.len() != 1 {
            return Err(format!(
                "deck {k} ({stem}): expected 1 commander, found {}",
                list.commanders.len()
            ));
        }
        // CR 903.5a, 903.5b, 903.5c: size, singleton and colour identity.
        if let Err(err) = linked.check(k, format) {
            return Err(format!("deck {k} ({stem}): {err:?}"));
        }
    }
    Ok(())
}

fn check_run(r: &SeedRun) -> Result<(), String> {
    let mut bad = Vec::new();
    // CR 104: the game ended (a draw counts as ended).
    if !r.over {
        bad.push(format!("not over (turns={})", r.turns));
    }
    if r.stalls != 0 {
        bad.push(format!("stalls={}", r.stalls));
    }
    if r.allocs != 0 {
        bad.push(format!("allocs={}", r.allocs));
    }
    if r.turns > TURNS {
        bad.push(format!("turns={} > {TURNS}", r.turns));
    }
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!("seed {}: {}", r.seed, bad.join(", ")))
    }
}

fn verdict_on(pool: &Pool, lists: &[List], stems: &[&str]) -> Result<String, String> {
    let linked = link::link(pool, lists).map_err(|r| format_refused(&r))?;
    check_decks(&linked, lists, stems)?;
    let runs = play(pool, lists, &SEEDS, TURNS)?;
    for run in &runs {
        check_run(run)?;
    }
    let replay = play(pool, lists, &[SEEDS[0]], TURNS)?;
    if replay.first() != runs.first() {
        return Err(format!(
            "seed {}: second run differed from first run",
            SEEDS[0]
        ));
    }
    let min_turns = runs.iter().map(|r| r.turns).min().unwrap_or(0);
    let max_turns = runs.iter().map(|r| r.turns).max().unwrap_or(0);
    let min_decisions = runs.iter().map(|r| r.decisions).min().unwrap_or(0);
    let max_decisions = runs.iter().map(|r| r.decisions).max().unwrap_or(0);
    let draws = runs.iter().filter(|r| r.winners == 0).count();
    Ok(format!(
        "decks={} seeds={} turns={min_turns}..{max_turns} decisions={min_decisions}..{max_decisions} draws={draws}",
        lists.len(),
        runs.len()
    ))
}

fn verdict_in(dir: &Path, stems: &[&str]) -> Result<String, String> {
    let lists = load_lists_in(dir, stems)?;
    let pool = pool().ok_or_else(|| "card release absent".to_owned())?;
    verdict_on(pool, &lists, stems)
}

/// A list's card count, compiled count (both with copies), and its distinct
/// compiled and blocked ids.
fn list_progress(
    pool: &Pool,
    list: &List,
    cache: &mut BTreeMap<String, bool>,
) -> (u32, u32, floors::Measured) {
    let mut cards = 0u32;
    let mut compiled = 0u32;
    let mut ids = floors::Measured::default();
    let entries = list
        .commanders
        .iter()
        .map(|id| (id.as_str(), 1u32))
        .chain(list.main.iter().map(|(id, n)| (id.as_str(), *n)));
    for (id, count) in entries {
        cards = cards.saturating_add(count);
        let ok = *cache
            .entry(id.to_owned())
            .or_insert_with(|| pool.reasons(id).is_empty());
        if ok {
            compiled = compiled.saturating_add(count);
            ids.compiled.insert(id.to_owned());
        } else if count > 0 {
            ids.blocked.insert(id.to_owned());
        }
    }
    (cards, compiled, ids)
}

/// Every list `m1_progress` measures, by its floors stem, with its deck text.
fn measured_lists() -> impl Iterator<Item = (String, &'static str)> {
    LISTS
        .iter()
        .map(|&(stem, text)| (stem.to_owned(), text))
        .chain(PLUS_LISTS.iter().map(|&(stem, text)| (format!("plus-{stem}"), text)))
}

#[test]
fn m1_verdict() {
    let Some(pool) = pool() else {
        println!("m1_verdict: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let stems: Vec<&str> = LISTS.iter().map(|&(stem, _)| stem).collect();
    let lists = embedded_lists(&LISTS);
    match verdict_on(pool, &lists, &stems) {
        Ok(summary) => println!("M1: MET {summary}"),
        Err(reason) => {
            println!("M1: NOT MET: {reason}");
            panic!("verdict not met: {reason}");
        }
    }
}

#[test]
#[ignore = "M1-sub: substituted lists; run with --ignored (needs the card release and GX_SUBS_DIR)"]
fn m1_sub_verdict() {
    let res = match sub_lists_dir() {
        Some(dir) => verdict_in(&dir, &SUB_LISTS).map(|summary| {
            let swaps = match count_swaps(&dir, &SUB_LISTS) {
                Some(n) => n.to_string(),
                None => "unknown".to_owned(),
            };
            format!("{summary} swaps={swaps}")
        }),
        None => Err(NO_SUB_LISTS.to_owned()),
    };
    match res {
        Ok(line) => println!("M1-sub: PLAYS {line}"),
        Err(reason) => {
            println!("M1-sub: FAILS: {reason}");
            panic!("substituted verdict failed: {reason}");
        }
    }
}

#[test]
fn m1_sub_stems_never_collide() {
    for sub in SUB_LISTS {
        assert!(
            sub.ends_with("-sub"),
            "substituted stem {sub:?} must end in -sub"
        );
        assert!(
            LISTS.iter().chain(&PLUS_LISTS).all(|&(stem, _)| stem != sub),
            "substituted stem {sub:?} collides with LISTS or PLUS_LISTS"
        );
    }
}

#[test]
fn m1_embedded_lists_are_complete() {
    for &(stem, text) in LISTS.iter().chain(&PLUS_LISTS) {
        let list = list_from_tsv(text);
        assert_eq!(
            list.commanders.len(),
            1,
            "embedded list {stem}: expected 1 commander"
        );
        assert_eq!(list.size(), 100, "embedded list {stem}: expected 100 cards");
    }
}

#[test]
fn m1_progress() {
    let Some(pool) = pool() else {
        println!("m1_progress: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let lists = embedded_lists(&LISTS);
    let mut cache: BTreeMap<String, bool> = BTreeMap::new();
    let mut now = BTreeMap::new();
    // The four committed M3 lists print under `plus-<stem>`, so tools/site/roadmap_sources.py
    // keeps them out of the M1 total; the floors hold them as they hold the M1 lists.
    for (stem, text) in measured_lists() {
        let (cards, compiled, ids) = list_progress(pool, &list_from_tsv(text), &mut cache);
        let blocked = ids.blocked.len();
        println!("m1_progress: {stem} cards={cards} compiled={compiled} blocked={blocked}");
        // the pins workflow's re-pin reads these (tools/ci/m1_floors.py)
        for (kind, set) in [("compiled", &ids.compiled), ("blocked", &ids.blocked)] {
            let line: Vec<&str> = set.iter().map(String::as_str).collect();
            println!("m1_ids: {stem} {kind} {}", line.join(" "));
        }
        now.insert(stem, ids);
    }
    match link::link(pool, &lists) {
        Ok(linked) => println!("m1_progress: link ok cards={}", linked.book.len()),
        Err(r) => println!("m1_progress: link refused: {}", format_refused(&r)),
    }
    let pinned = floors::parse(FLOORS).unwrap_or_else(|e| panic!("{e}"));
    let compiles = |id: &str| pool.reasons(id).is_empty();
    let in_tree = |stem: &str| floors::deck_in_tree(stem, LISTS[0].0);
    let bad = floors::violations(&pinned, &now, &compiles, &in_tree);
    assert!(bad.is_empty(), "m1_progress: the M1 floors: {}", bad.join("; "));
}

/// The committed floors parse, and a list they hold whose deck file is in the tree is
/// one `m1_progress` measures (no card release needed).
#[test]
fn m1_floored_decks_in_the_tree_are_measured() {
    let pinned = floors::parse(FLOORS).unwrap_or_else(|e| panic!("{e}"));
    assert!(!pinned.is_empty(), "m1.floors holds no list");
    let stems: BTreeSet<String> = measured_lists().map(|(stem, _)| stem).collect();
    for stem in pinned.keys() {
        assert!(
            stems.contains(*stem) || !floors::deck_in_tree(stem, LISTS[0].0),
            "m1.floors: list {stem}'s deck file is in the tree and m1_progress does not measure it"
        );
    }
    assert!(floors::deck_in_tree(LISTS[0].0, LISTS[0].0));
    assert!(!floors::deck_in_tree("plus-999", LISTS[0].0));
}

#[test]
fn m1_lists_read() {
    let text = "\
1\t00000000-0000-4000-8000-000000000001\tcommander
1\t00000000-0000-4000-8000-000000000002\tmain
12\t00000000-0000-4000-8000-000000000003\tmain
2\t00000000-0000-4000-8000-000000000004\tcommander
";
    let list = list_from_tsv(text);
    assert_eq!(
        list.commanders,
        vec![
            "00000000-0000-4000-8000-000000000001",
            "00000000-0000-4000-8000-000000000004",
            "00000000-0000-4000-8000-000000000004",
        ]
    );
    assert_eq!(
        list.main,
        vec![
            ("00000000-0000-4000-8000-000000000002".to_owned(), 1),
            ("00000000-0000-4000-8000-000000000003".to_owned(), 12),
        ]
    );
    assert_eq!(list.size(), 16);
}
