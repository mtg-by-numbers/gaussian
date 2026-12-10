//! Milestone M1 verdict: four real preconstructed Commander deck lists link into
//! one program without stand-ins, pass the Commander deck check (CR 903.5a,
//! 903.5b, 903.5c), and play eight four-seat games to the end (CR 104) with zero
//! stalls, zero armed allocations and deterministic replay.
//!
//! Run the verdict (needs the pinned card release and the four `.ids.tsv` deck
//! lists):
//!
//! ```sh
//! GX_ORACLE_REQUIRE=1 cargo test -p gx-bench --test tests m1_precons:: -- --ignored --nocapture 2>&1 | grep '^M1'
//! ```
//!
//! Prints counts and refusal kinds only; never prints a card name.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Section};
use gx_bench::real_cmdr::playable::{SeedRun, play};
use gx_prog::format::{FORMATS, FormatId};

/// The four deck list stems (numbers in the gitignored deck cache, never names).
const LISTS: [&str; 4] = ["001", "002", "004", "005"];
/// The five M1+ precon list stems (the Foundations Commander decks), read from `GX_M1PLUS_DIR`.
const PLUS_LISTS: [&str; 5] = ["001", "002", "003", "004", "005"];
/// The four substituted deck list stems written by `tools/decks/subs.py`.
const SUB_LISTS: [&str; 4] = ["001-sub", "002-sub", "004-sub", "005-sub"];
const SEEDS: [u64; 8] = [1, 2, 3, 4, 5, 6, 7, 8];
const TURNS: u32 = 240;
const NO_LISTS: &str = "no deck lists: set GX_DECKS_DIR";
const NO_SUB_LISTS: &str = "no substituted lists: set GX_SUBS_DIR";

fn has_all_lists(dir: &Path, stems: &[&str]) -> bool {
    stems
        .iter()
        .all(|stem| dir.join(format!("{stem}.ids.tsv")).is_file())
}

fn lists_dir() -> Option<PathBuf> {
    let committed = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/m1");
    if has_all_lists(&committed, &LISTS) {
        return Some(committed);
    }
    std::env::var_os("GX_DECKS_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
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

fn load_lists() -> Result<Vec<List>, String> {
    let dir = lists_dir().ok_or_else(|| NO_LISTS.to_owned())?;
    if !has_all_lists(&dir, &LISTS) {
        return Err(NO_LISTS.to_owned());
    }
    load_lists_in(&dir, &LISTS)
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

fn verdict_in(dir: &Path, stems: &[&str]) -> Result<String, String> {
    let lists = load_lists_in(dir, stems)?;
    let pool = Pool::load().map_err(|e| match e {
        Missing::Absent => "card release absent".to_owned(),
        Missing::Broken(msg) => msg,
    })?;
    let linked = link::link(&pool, &lists).map_err(|r| format_refused(&r))?;
    check_decks(&linked, &lists, stems)?;
    let runs = play(&pool, &lists, &SEEDS, TURNS)?;
    for run in &runs {
        check_run(run)?;
    }
    let replay = play(&pool, &lists, &[SEEDS[0]], TURNS)?;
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

#[test]
#[ignore = "M1 verdict: run with --ignored (needs the card release and the deck lists)"]
fn m1_verdict() {
    let res = match lists_dir() {
        Some(dir) if has_all_lists(&dir, &LISTS) => verdict_in(&dir, &LISTS),
        _ => Err(NO_LISTS.to_owned()),
    };
    match res {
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
            !LISTS.contains(&sub),
            "substituted stem {sub:?} collides with LISTS"
        );
    }
}

#[test]
fn m1_progress() {
    let lists = match load_lists() {
        Ok(lists) => lists,
        Err(why) => {
            println!("m1_progress: SKIP: {why}");
            return;
        }
    };
    let pool = match Pool::load() {
        Ok(pool) => pool,
        Err(Missing::Absent) => {
            println!("m1_progress: SKIP: card release absent");
            return;
        }
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    let mut cache: BTreeMap<String, bool> = BTreeMap::new();
    for (stem, list) in LISTS.iter().zip(&lists) {
        let (cards, compiled, blocked) = list_progress(&pool, list, &mut cache);
        println!("m1_progress: {stem} cards={cards} compiled={compiled} blocked={blocked}");
    }
    // The five M1+ precon lists, when `GX_M1PLUS_DIR` holds them (they are not committed): the same
    // line per list under `plus-<stem>`, read by tools/ci/m1_floors.py.
    if let Some(dir) = std::env::var_os("GX_M1PLUS_DIR").filter(|s| !s.is_empty()) {
        let dir = PathBuf::from(dir);
        if has_all_lists(&dir, &PLUS_LISTS) {
            let plus = load_lists_in(&dir, &PLUS_LISTS).unwrap_or_else(|e| panic!("{e}"));
            for (stem, list) in PLUS_LISTS.iter().zip(&plus) {
                let (cards, compiled, blocked) = list_progress(&pool, list, &mut cache);
                println!(
                    "m1_progress: plus-{stem} cards={cards} compiled={compiled} blocked={blocked}"
                );
            }
        } else {
            println!("m1_progress: SKIP plus: GX_M1PLUS_DIR lacks a list");
        }
    }
    match link::link(&pool, &lists) {
        Ok(linked) => println!("m1_progress: link ok cards={}", linked.book.len()),
        Err(r) => println!("m1_progress: link refused: {}", format_refused(&r)),
    }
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
