//! Single-blocker report: the pool cards that refuse for exactly one reason,
//! grouped by that reason and ranked by cards unlocked per fix. A card counts
//! under a front-end kind (or `shape:` reason) when that is its only
//! front-end refusal, and under a compile refusal (`engine:` or `compile:`)
//! when it lowers and the compiler refuses it. Report only: nothing is
//! pinned and nothing is written.
//!
//! ```text
//! cargo run --release -p gx-compile --example single_blocker -- [--top N] [--ids] [--weight FILE]...
//! ```
//!
//! Each `--weight FILE` names Oracle ids (any whitespace- or tab-separated
//! token shaped like an Oracle id counts); a single-blocker card among them
//! is a deck card and scores double. `--ids` prints each reason's Oracle ids.
//! The first line counts the pool's cards, lowered and compiled (as the
//! census does), and the weighted ids that compile. Then it prints
//! `reason<TAB>cards<TAB>deck<TAB>score<TAB>layer`, best score first.
//! Skips, saying so, when the release is absent.

use gx_front::{lower, ogram};
use std::collections::{BTreeMap, BTreeSet};

/// Whether `t` is shaped like an Oracle id (8-4-4-4-12 hex digits).
fn is_id(t: &str) -> bool {
    let parts: Vec<&str> = t.split('-').collect();
    parts.len() == 5
        && parts
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(p, n)| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The layer a reason is fixed in: the front end's lowering, or the
/// compiler's `compile:`/`engine:` refusals.
fn layer(reason: &str) -> &'static str {
    if reason.starts_with("engine:") {
        "engine"
    } else if reason.starts_with("compile:") {
        "compile"
    } else {
        "lower"
    }
}

/// The ranked rows: `(reason, ids, deck cards, score)`, best score first,
/// then most cards, then by name.
fn rank<'a>(
    by: &'a BTreeMap<String, Vec<String>>,
    deck: &BTreeSet<String>,
) -> Vec<(&'a str, &'a [String], usize, usize)> {
    let mut rows: Vec<_> = by
        .iter()
        .map(|(r, ids)| {
            let d = ids.iter().filter(|i| deck.contains(*i)).count();
            (r.as_str(), ids.as_slice(), d, ids.len() + d)
        })
        .collect();
    rows.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then(b.1.len().cmp(&a.1.len()))
            .then(a.0.cmp(b.0))
    });
    rows
}

fn main() {
    let mut top = usize::MAX;
    let mut show_ids = false;
    let mut deck = BTreeSet::new();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--top" => top = args.next().and_then(|n| n.parse().ok()).expect("--top N"),
            "--ids" => show_ids = true,
            "--weight" => {
                let path = args.next().expect("--weight FILE");
                let text = std::fs::read_to_string(&path).expect("read the weight file");
                deck.extend(
                    text.split(|c: char| c.is_whitespace() || c == ',')
                        .filter(|t| is_id(t))
                        .map(str::to_owned),
                );
            }
            other => panic!("unknown argument {other}"),
        }
    }
    let Some(dir) = ogram::default_dir() else {
        println!("single-blocker: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens(&rel).expect("the faces decode");
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, refusals) in &run.verdicts {
        let set: BTreeSet<&String> = refusals.iter().collect();
        if let [one] = set.into_iter().collect::<Vec<_>>().as_slice() {
            by.entry((*one).clone()).or_default().push(id.clone());
        }
    }
    let st = gx_compile::filter::Subtypes::default();
    let (mut compiled, mut deck_compiled) = (0, 0);
    for l in &run.cards {
        st.next_judged();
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
            Ok(_) => {
                compiled += 1;
                deck_compiled += usize::from(deck.contains(&l.oracle_id));
            }
            Err(k) => by.entry(k).or_default().push(l.oracle_id.clone()),
        }
    }
    let rows = rank(&by, &deck);
    let singles: usize = rows.iter().map(|r| r.1.len()).sum();
    println!(
        "single-blocker: cards {} lowered {} compiled {compiled} single {} reasons {} \
         weight-ids {} weight-compiled {deck_compiled}",
        run.census.cards,
        run.census.lowerable,
        singles,
        rows.len(),
        deck.len()
    );
    for (r, ids, d, score) in rows.into_iter().take(top) {
        println!("{r}\t{}\t{d}\t{score}\t{}", ids.len(), layer(r));
        if show_ids {
            for i in ids {
                let mark = if deck.contains(i) { "\tdeck" } else { "" };
                println!("\t{i}{mark}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_recognised_by_shape() {
        assert!(is_id("0dd894cb-1968-471c-af08-ea7ec5ce8428"));
        assert!(!is_id("commander"));
        assert!(!is_id("0dd894cb-1968-471c-af08-ea7ec5ce842"));
    }

    #[test]
    fn deck_cards_score_double() {
        let by: BTreeMap<String, Vec<String>> = [
            ("a".to_owned(), vec!["1".to_owned(), "2".to_owned()]),
            ("b".to_owned(), vec!["3".to_owned()]),
            ("compile:c".to_owned(), vec!["4".to_owned()]),
        ]
        .into();
        let deck: BTreeSet<String> = ["3".to_owned(), "4".to_owned()].into();
        let rows = rank(&by, &deck);
        let names: Vec<_> = rows.iter().map(|r| (r.0, r.3)).collect();
        assert_eq!(names, [("a", 2), ("b", 2), ("compile:c", 2)]);
        assert_eq!(layer("compile:c"), "compile");
        assert_eq!(layer("engine:x"), "engine");
        assert_eq!(layer("Effect::Foo"), "lower");
    }
}
