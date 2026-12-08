//! Unit tests for `xengine`'s `--list-cards --facts-table`, `--check --format`,
//! `--min-deck-size`, and `--resolve` CLI flags.

use std::path::PathBuf;

use gx_prog::format::FormatId;

use crate::parse;

#[test]
fn parse_facts_check_and_resolve_flags() {
    let p = |xs: &[&str]| parse(&xs.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    let a = p(&["--list-cards", "--facts-table"]).expect("facts-table");
    assert!(a.list && a.facts_table);
    let a = p(&[
        "--check",
        "--decks",
        "d",
        "--format",
        "Legacy",
        "--min-deck-size",
        "40",
    ])
    .expect("check format");
    assert!(a.check && a.min_deck_size == Some(40));
    assert_eq!(a.format.map(|f| f.id), Some(FormatId::Legacy));
    assert_eq!(
        p(&["--resolve", "names.txt"]).expect("resolve").resolve,
        Some(PathBuf::from("names.txt"))
    );
    for bad in [
        &["--facts-table"][..],
        &["--format", "legacy"],
        &["--check", "--decks", "d", "--min-deck-size", "40"],
        &["--check", "--decks", "d", "--format", "bogus"],
        &["--resolve", "names.txt", "--list-cards"],
    ] {
        assert!(p(bad).is_err(), "{bad:?}");
    }
}
