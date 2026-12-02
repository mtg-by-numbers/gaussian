//! Every CR 701 keyword-action id names a home across the four 701 rule maps
//! (#41).
//!
//! Reads `docs/rules/701-*.md` and `tools/spike/cr-ids.txt` via `include_str!`
//! and checks that:
//! - every top-level `701.N` id at the pin is covered by exactly one rule-map
//!   row (or listed in the `NO_ROW` ratchet, which may only shrink);
//! - every row's Home cell is non-empty and not `none` unless its Mechanism is
//!   `definition`;
//! - every row's Mechanism cell is one of the mechanisms used by the 701 docs.

gx_alloc::install!();

use std::collections::{BTreeMap, BTreeSet};

const CR_IDS: &str = include_str!("../../../tools/spike/cr-ids.txt");

const DOCS_701: &[(&str, &str)] = &[
    (
        "701-moving-cards.md",
        include_str!("../../../docs/rules/701-moving-cards.md"),
    ),
    (
        "701-counters-and-marks.md",
        include_str!("../../../docs/rules/701-counters-and-marks.md"),
    ),
    (
        "701-information.md",
        include_str!("../../../docs/rules/701-information.md"),
    ),
    (
        "701-choices-and-faces.md",
        include_str!("../../../docs/rules/701-choices-and-faces.md"),
    ),
];

/// Top-level `701.N` ids unmapped at 9fc82a40 (ratchet: may only shrink).
const NO_ROW: &[&str] = &[];

/// Mechanisms used in the four 701 rule-map tables.
const MECHANISMS: &[&str] = &[
    "compile",
    "deferred",
    "definition",
    "event",
    "frame",
    "front",
    "index",
    "op",
];

struct Row<'a> {
    doc: &'a str,
    cr: &'a str,
    home: &'a str,
    mechanism: &'a str,
}

fn is_top_level_701(id: &str) -> bool {
    id.strip_prefix("701.")
        .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
}

fn top_level_701_ids() -> Vec<&'static str> {
    CR_IDS
        .lines()
        .map(str::trim)
        .filter(|line| is_top_level_701(line))
        .collect()
}

fn parse_rule_map<'a>(doc: &'a str, text: &'a str) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    let mut in_map = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line == "## Rule map" {
            in_map = true;
            continue;
        }
        if in_map && line.starts_with("## ") {
            break;
        }
        if !in_map || !line.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() < 4 || cells[0] == "CR" || cells[0].starts_with("---") {
            continue;
        }
        rows.push(Row {
            doc,
            cr: cells[0],
            home: cells[2],
            mechanism: cells[3].trim_matches('`'),
        });
    }
    rows
}

fn row_starts(cr_cell: &str) -> Vec<&str> {
    cr_cell
        .split(',')
        .map(|part| part.split('-').next().unwrap_or("").trim())
        .filter(|id| !id.is_empty())
        .collect()
}

fn check_rows(rows: &[Row<'_>], top_ids: &[&str], no_row: &[&str]) {
    let top_set: BTreeSet<&str> = top_ids.iter().copied().collect();
    let no_row_set: BTreeSet<&str> = no_row.iter().copied().collect();
    let mut covered: BTreeMap<&str, Vec<&Row<'_>>> = BTreeMap::new();

    for row in rows {
        assert!(
            MECHANISMS.contains(&row.mechanism),
            "{}: CR `{}` has unknown mechanism `{}`",
            row.doc,
            row.cr,
            row.mechanism
        );
        let empty_home = row.home.is_empty() || row.home == "none";
        assert!(
            !empty_home || row.mechanism == "definition",
            "{}: CR `{}` has empty/`none` home with mechanism `{}`",
            row.doc,
            row.cr,
            row.mechanism
        );
        for start in row_starts(row.cr) {
            if top_set.contains(start) {
                covered.entry(start).or_default().push(row);
            }
        }
    }

    for &id in no_row {
        assert!(
            top_set.contains(id),
            "NO_ROW entry `{id}` is not a top-level 701.N id"
        );
        assert!(
            !covered.contains_key(id),
            "NO_ROW entry `{id}` now has a rule-map row; remove it from NO_ROW"
        );
    }

    for &id in top_ids {
        let hits = covered.get(id).map_or(0, Vec::len);
        if no_row_set.contains(id) {
            assert_eq!(hits, 0, "NO_ROW id `{id}` also has a row");
        } else {
            assert_eq!(
                hits, 1,
                "CR `{id}` must be covered by exactly one rule-map row across 701-*.md (found {hits})"
            );
        }
    }
}

#[test]
fn every_cr_701_id_names_a_home() {
    let top_ids = top_level_701_ids();
    assert_eq!(top_ids.len(), 72, "expected 72 top-level 701.N ids at pin");

    let mut rows = Vec::new();
    for &(doc, text) in DOCS_701 {
        let parsed = parse_rule_map(doc, text);
        assert!(!parsed.is_empty(), "{doc}: no rule-map rows parsed");
        rows.extend(parsed);
    }
    check_rows(&rows, &top_ids, NO_ROW);
}
