//! The pipeline census as floors: every tracked-format pool card of the
//! pinned release is lowered (`gx-front::lower`) and compiled
//! (`gx-compile::layout`); a card the front end refuses counts under its
//! missing kinds, one it lowers but the compiler or the engine cannot take
//! under the compile refusal (`engine:` or `compile:` kinds). Four floors hold:
//! `census.counts` has three (cards, lowered, compiled) and `census.ids` the
//! sorted Oracle ids of every card that compiles. A count may rise with no
//! edit to either file; a fall below a floor, a missing or malformed line, or
//! one listed id that stops compiling fails, so a change that loses cards
//! cannot hide behind one that gains as many. The top refusing kinds are
//! printed, never pinned, so two branches that each lower more cards never
//! edit the same number. Only the `pins` workflow (`tools/ci/pins.py`)
//! raises the floors, on main after merges, with `GX_CENSUS_PIN=1`: it
//! writes the larger of each floor and this run's count and the union of the
//! id sets, and refuses when any is below its floor.
//! A floor is lowered only by a hand edit in a reviewed diff. Skips, saying
//! so, when the release is absent.

gx_alloc::install!();

use gx_front::census::Census;
use gx_front::{lower, ogram};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Top refusing kinds printed.
const TOP: usize = 20;

/// The floor keys, in file order.
const KEYS: [&str; 3] = ["cards", "lowered", "compiled"];

const PINNED: &str = include_str!("census.counts");
const PINNED_IDS: &str = include_str!("census.ids");

/// The three floors of a `census.counts` text; a missing or malformed line is an error naming
/// its key, never a zero.
fn floors(text: &str) -> Result<[usize; 3], String> {
    let mut out = [0; 3];
    for (slot, key) in out.iter_mut().zip(KEYS) {
        let line = text
            .lines()
            .find(|l| l.split('\t').next() == Some(key))
            .ok_or_else(|| format!("census.counts has no `{key}` line"))?;
        *slot = line
            .split('\t')
            .nth(1)
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("census.counts: the `{key}` line is not `{key}<TAB>number`"))?;
    }
    Ok(out)
}

/// The floors file's text for these counts.
fn render(c: [usize; 3]) -> String {
    format!("cards\t{}\nlowered\t{}\ncompiled\t{}\n", c[0], c[1], c[2])
}

/// The text a re-pin writes: the larger of each floor and `now`; an error, writing nothing,
/// when any count is below its floor.
fn repin(old: &str, now: [usize; 3]) -> Result<String, String> {
    let old = floors(old)?;
    let low: Vec<String> = KEYS
        .iter()
        .zip(old.iter().zip(now))
        .filter(|(_, (f, n))| n < *f)
        .map(|(k, (f, n))| format!("{k} {n} (floor {f})"))
        .collect();
    if !low.is_empty() {
        return Err(format!(
            "refusing to re-pin below the floors: {}; lower a floor by hand in a reviewed diff",
            low.join(", ")
        ));
    }
    Ok(render([
        old[0].max(now[0]),
        old[1].max(now[1]),
        old[2].max(now[2]),
    ]))
}

/// The floor ids of a `census.ids` text: one per line, blank lines ignored.
fn id_set(text: &str) -> BTreeSet<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect()
}

/// Up to ten floor ids that are not in `now`; empty when every one still compiles.
fn lost<'a>(floor: &BTreeSet<&'a str>, now: &BTreeSet<&str>) -> Vec<&'a str> {
    floor
        .iter()
        .filter(|i| !now.contains(**i))
        .take(10)
        .copied()
        .collect()
}

/// The text a re-pin writes for the ids: the union of the old set and `now`, sorted.
fn repin_ids(old: &str, now: &BTreeSet<&str>) -> String {
    let all: BTreeSet<&str> = id_set(old).union(now).copied().collect();
    all.iter().map(|i| format!("{i}\n")).collect()
}

#[test]
fn census_ratchet() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let (front, cards) = (&run.census, Arc::clone(&run.cards));
    // The pipeline census: the front end's refusals, then the compiler's.
    let mut c = Census::default();
    for (k, n) in &front.refusing {
        c.refusing.insert(k.clone(), *n);
    }
    let mut compiled = 0;
    let mut ids = BTreeSet::new();
    let mut compile_refused = BTreeSet::new();
    let mut families = std::collections::BTreeMap::<&str, usize>::new();
    let mut layouts = std::collections::BTreeMap::<gx_ir::card::Layout, usize>::new();
    let st = gx_compile::filter::Subtypes::default();
    // CR 201.4: a name a granted ability names resolves against the program's cards.
    st.set_card_names(cards.iter().enumerate().map(|(i, l)| (l.name.as_str(), i as u16 + 1)));
    for l in cards.iter() {
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        match gx_compile::layout::compile_lowered(&faces, l.layout, &levels, case, &st) {
            Ok(rows) => {
                compiled += 1;
                ids.insert(l.oracle_id.as_str());
                *families
                    .entry(gx_compile::family::family(&l.card, &l.kinds, &rows[0]))
                    .or_default() += 1;
                *layouts.entry(l.layout).or_default() += 1;
            }
            Err(k) => {
                compile_refused.insert(l.oracle_id.as_str());
                *c.refusing.entry(k).or_default() += 1;
            }
        }
    }
    tokens(&run.verdicts, &compile_refused, &run.token_faces);
    for (f, n) in &families {
        println!("census: family {f}\t{n}");
    }
    for (layout, n) in &layouts {
        println!("census: layout {layout:?}\t{n}");
    }
    let now = render([front.cards, front.lowerable, compiled]);
    print!("census:\n{now}");
    for (name, n) in c.top(TOP) {
        println!("census: top {name}\t{n}");
    }
    let mut sole: Vec<_> = front.sole.iter().collect();
    sole.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (k, n) in sole.into_iter().take(TOP) {
        println!("census: sole {k}\t{n}");
    }
    // Every reason, for the measures page's full list: the cards it refuses,
    // and the cards on which it is the only gap.
    for (k, n) in &c.refusing {
        println!("census: kind {k}\t{n}");
    }
    for (k, n) in &front.sole {
        println!("census: alone {k}\t{n}");
    }
    for (k, n) in c
        .refusing
        .iter()
        .filter(|(k, _)| k.starts_with("engine:") || k.starts_with("compile:"))
    {
        println!("census: compile {k}\t{n}");
    }
    let counts = [front.cards, front.lowerable, compiled];
    if std::env::var_os("GX_CENSUS_PIN").is_some() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let text = repin(PINNED, counts).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(dir.join("census.counts"), text).expect("write the pin");
        std::fs::write(dir.join("census.ids"), repin_ids(PINNED_IDS, &ids)).expect("write the ids");
        return;
    }
    let fl = floors(PINNED).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        counts.iter().zip(fl).all(|(n, f)| *n >= f),
        "the census fell: cards {} (floor {}), lowered {} (floor {}), compiled {compiled} \
         (floor {})",
        counts[0],
        fl[0],
        counts[1],
        fl[1],
        fl[2]
    );
    let gone = lost(&id_set(PINNED_IDS), &ids);
    assert!(
        gone.is_empty(),
        "cards in census.ids no longer compile (first {}): {}",
        gone.len(),
        gone.join(" ")
    );
}

/// Token making (B26): the token-making operations of every pool card
/// (`all`, what the census refused before token making lowered) and of
/// every one the pipeline still refuses (`refused`), by recipe, count, who,
/// entry and the characteristics a defined recipe names; the top 30 rows of
/// each, printed, never pinned.
fn tokens(
    front: &std::collections::BTreeMap<String, Vec<lower::Refusal>>,
    compile: &BTreeSet<&str>,
    faces: &[(String, Vec<String>)],
) {
    let mut all = std::collections::BTreeMap::<&str, usize>::new();
    let mut ref_rows = std::collections::BTreeMap::<&str, usize>::new();
    for (id, profs) in faces {
        let is_refused =
            front.get(id).is_some_and(|k| !k.is_empty()) || compile.contains(id.as_str());
        for s in profs {
            *all.entry(s.as_str()).or_default() += 1;
            if is_refused {
                *ref_rows.entry(s.as_str()).or_default() += 1;
            }
        }
    }
    for (what, rows) in [("all", all), ("refused", ref_rows)] {
        let mut top: Vec<_> = rows.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let total: usize = rows.values().sum();
        println!(
            "census: tokens {what}: {} rows, {total} card rows",
            rows.len()
        );
        for (k, n) in top.into_iter().take(30) {
            println!("census: tokens {what} {n}\t{k}");
        }
    }
}

#[cfg(test)]
mod floor_rules {
    use super::*;

    const OK: &str = "cards\t10\nlowered\t4\ncompiled\t2\n";

    #[test]
    fn a_missing_or_malformed_line_is_an_error_not_zero() {
        assert_eq!(floors(OK), Ok([10, 4, 2]));
        let e = floors("cards\t10\nlowered\t4\n").unwrap_err();
        assert!(e.contains("compiled"), "{e}");
        let e = floors("cards\t10\nlowered\tx\ncompiled\t2\n").unwrap_err();
        assert!(e.contains("lowered"), "{e}");
        assert!(floors("").is_err());
    }

    #[test]
    fn a_repin_never_lowers_a_floor() {
        let e = repin(OK, [10, 3, 2]).unwrap_err();
        assert!(e.contains("lowered 3 (floor 4)"), "{e}");
        assert_eq!(repin(OK, [12, 4, 5]), Ok(render([12, 4, 5])));
        assert_eq!(repin(OK, [10, 4, 2]).as_deref(), Ok(OK));
        assert!(repin("cards\t1\n", [9, 9, 9]).is_err());
    }

    #[test]
    fn a_swap_fails_naming_the_lost_id() {
        let floor = id_set("a\nb\nc\n");
        let now: BTreeSet<&str> = ["a", "c", "d"].into();
        assert_eq!(now.len(), floor.len(), "the net count is unchanged");
        assert_eq!(lost(&floor, &now), ["b"]);
        assert!(lost(&floor, &["a", "b", "c", "d"].into()).is_empty());
        let many: String = (0..30).map(|i| format!("{i:02}\n")).collect();
        assert_eq!(lost(&id_set(&many), &BTreeSet::new()).len(), 10);
    }

    #[test]
    fn the_id_repin_is_a_sorted_union() {
        let now: BTreeSet<&str> = ["c", "a"].into();
        assert_eq!(repin_ids("b\na\n", &now), "a\nb\nc\n");
    }
}
