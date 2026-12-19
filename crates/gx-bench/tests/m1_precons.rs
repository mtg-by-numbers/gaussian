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
/// under `plus-<stem>` (held to their floors there; ignored by
/// `tools/site/roadmap_sources.py`).
const PLUS_LISTS: [(&str, &str); 4] = [
    ("093", include_str!("m1/093.ids.tsv")),
    ("094", include_str!("m1/094.ids.tsv")),
    ("095", include_str!("m1/095.ids.tsv")),
    ("096", include_str!("m1/096.ids.tsv")),
];
/// The four substituted deck list stems written by `tools/decks/subs.py`.
const SUB_LISTS: [&str; 4] = ["001-sub", "002-sub", "004-sub", "005-sub"];
/// Each list's compiled-card floor and blocked-card ceiling (roadmap F4), one
/// `<list> TAB <compiled> TAB <blocked>` line per list, raised on main by the pins
/// workflow (`tools/ci/m1_floors.py repin`); `m1_progress` fails a run under them.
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

fn list_progress(
    pool: &Pool,
    list: &List,
    cache: &mut BTreeMap<String, bool>,
) -> (u32, u32, usize) {
    let mut cards = 0u32;
    let mut compiled = 0u32;
    let mut blocked: BTreeSet<&str> = BTreeSet::new();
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
        } else if count > 0 {
            blocked.insert(id);
        }
    }
    (cards, compiled, blocked.len())
}

type Floors = BTreeMap<String, (u32, usize)>;

/// The floors file's lines; a malformed line is an error naming it, never a zero
/// (the same reading as `tools/ci/m1_floors.py`).
fn parse_floors(text: &str) -> Result<Floors, String> {
    let mut out = Floors::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = || format!("m1.floors:{}: not `<list> TAB <compiled> TAB <blocked>`", n + 1);
        let mut f = line.split('\t');
        let (Some(stem), Some(c), Some(b), None) = (f.next(), f.next(), f.next(), f.next()) else {
            return Err(bad());
        };
        let c = c.parse().map_err(|_| bad())?;
        let b = b.parse().map_err(|_| bad())?;
        out.insert(stem.to_owned(), (c, b));
    }
    Ok(out)
}

/// What fails the floors: a list compiling fewer cards than its floor, blocking
/// more cards than its ceiling, or floored and not measured. A measured list with
/// no floor yet passes (the pins workflow adds it).
fn floor_violations(floors: &Floors, counts: &Floors) -> Vec<String> {
    let mut bad = Vec::new();
    for (stem, &(fc, fb)) in floors {
        match counts.get(stem) {
            None => bad.push(format!("list {stem} has a floor and was not measured")),
            Some(&(c, b)) => {
                if c < fc {
                    bad.push(format!("list {stem} compiles {c}, below its floor {fc}"));
                }
                if b > fb {
                    bad.push(format!("list {stem} blocks {b} cards, above its ceiling {fb}"));
                }
            }
        }
    }
    bad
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
    let mut counts = Floors::new();
    for (&(stem, _), list) in LISTS.iter().zip(&lists) {
        let (cards, compiled, blocked) = list_progress(pool, list, &mut cache);
        println!("m1_progress: {stem} cards={cards} compiled={compiled} blocked={blocked}");
        counts.insert(stem.to_owned(), (compiled, blocked));
    }
    // The four committed M3 lists, under `plus-<stem>` so tools/site/roadmap_sources.py
    // keeps them out of the M1 total; their counts are held to the floors as the M1 lists' are.
    for &(stem, text) in &PLUS_LISTS {
        let list = list_from_tsv(text);
        let (cards, compiled, blocked) = list_progress(pool, &list, &mut cache);
        println!("m1_progress: plus-{stem} cards={cards} compiled={compiled} blocked={blocked}");
        counts.insert(format!("plus-{stem}"), (compiled, blocked));
    }
    match link::link(pool, &lists) {
        Ok(linked) => println!("m1_progress: link ok cards={}", linked.book.len()),
        Err(r) => println!("m1_progress: link refused: {}", format_refused(&r)),
    }
    let floors = parse_floors(FLOORS).unwrap_or_else(|e| panic!("{e}"));
    let bad = floor_violations(&floors, &counts);
    assert!(bad.is_empty(), "m1_progress: under the M1 floors: {}", bad.join("; "));
}

/// The committed floors parse, and each names a list `m1_progress` measures, so a
/// floor can never sit unread.
#[test]
fn m1_floors_name_measured_lists() {
    let floors = parse_floors(FLOORS).unwrap_or_else(|e| panic!("{e}"));
    assert!(!floors.is_empty(), "m1.floors holds no floor");
    let stems: BTreeSet<String> = LISTS
        .iter()
        .map(|&(stem, _)| stem.to_owned())
        .chain(PLUS_LISTS.iter().map(|&(stem, _)| format!("plus-{stem}")))
        .collect();
    for stem in floors.keys() {
        assert!(stems.contains(stem), "m1.floors: list {stem} is not measured");
    }
}

#[test]
fn m1_floors_fail_a_lowered_count() {
    let floors = parse_floors("001\t100\t0\nplus-093\t99\t1\n").unwrap();
    let at = |a: (u32, usize), b: (u32, usize)| -> Floors {
        [("001".to_owned(), a), ("plus-093".to_owned(), b)].into_iter().collect()
    };
    assert!(floor_violations(&floors, &at((100, 0), (99, 1))).is_empty());
    assert!(floor_violations(&floors, &at((100, 0), (100, 0))).is_empty());
    let mut extra = at((100, 0), (99, 1));
    extra.insert("002".to_owned(), (3, 50));
    assert!(floor_violations(&floors, &extra).is_empty(), "an unfloored list is report-only");
    assert_eq!(
        floor_violations(&floors, &at((99, 1), (99, 1))),
        vec![
            "list 001 compiles 99, below its floor 100",
            "list 001 blocks 1 cards, above its ceiling 0",
        ]
    );
    assert_eq!(
        floor_violations(&floors, &at((100, 0), (99, 2))),
        vec!["list plus-093 blocks 2 cards, above its ceiling 1"]
    );
    let mut missing = at((100, 0), (99, 1));
    missing.remove("plus-093");
    assert_eq!(
        floor_violations(&floors, &missing),
        vec!["list plus-093 has a floor and was not measured"]
    );
}

#[test]
fn m1_floors_refuse_a_malformed_line() {
    for text in ["001\t100\n", "001\t100\t0\t7\n", "001\tx\t0\n", "001 100 0\n"] {
        assert!(parse_floors(text).is_err(), "{text:?} parsed");
    }
    assert_eq!(parse_floors("# note\n\n001\t5\t2\n").unwrap().len(), 1);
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
