//! `gx-ledger --alike`: wrong engines that are copies of one another
//! (docs/hld/16-scenarios.md, One id per kill).

use gx_scenario::ledger::alike::{self, Wrong};
use std::collections::BTreeMap;

fn wrong(name: &str, ids: &[&str], ran: &[(&str, Option<&str>)]) -> Wrong {
    Wrong {
        name: name.into(),
        ids: ids.iter().map(|s| (*s).to_string()).collect(),
        ran: ran
            .iter()
            .map(|(p, f)| ((*p).to_string(), f.map(str::to_string)))
            .collect::<BTreeMap<_, _>>(),
    }
}

/// A runner over a table of `(wrong, scenario) -> fact`; a pair not listed passes.
fn table<'a>(
    rows: &'a [(&'a str, &'a str, &'a str)],
    calls: &'a std::cell::RefCell<Vec<(String, String)>>,
) -> impl FnMut(&str, &str) -> Option<String> + 'a {
    move |w, p| {
        calls.borrow_mut().push((w.into(), p.into()));
        rows.iter()
            .find(|r| r.0 == w && r.1 == p)
            .map(|r| r.2.to_string())
    }
}

#[test]
fn a_copy_under_another_name_is_a_pair() {
    let mut ws = vec![
        wrong("A", &["1.1"], &[("s/a", Some("x=1")), ("s/b", None)]),
        wrong("B", &["2.2"], &[("s/a", Some("x=1")), ("s/c", Some("y=2"))]),
    ];
    // A is run on s/c and B on s/b: the same facts there.
    let rows = [("A", "s/c", "y=2")];
    let calls = Default::default();
    let found = alike::find(&mut ws, table(&rows, &calls));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].members, vec![0, 1]);
    assert_eq!(found[0].fails, 2);
    let mut seen = calls.into_inner();
    seen.sort();
    assert_eq!(
        seen,
        vec![("A".into(), "s/c".into()), ("B".into(), "s/b".into())],
        "each runs on the other's scenarios and no more"
    );
    let l = alike::lines(&ws, &found);
    assert_eq!(l.len(), 1);
    assert!(l[0].contains("A [1.1]\tB [2.2]"), "{l:?}");
}

#[test]
fn two_that_differ_are_none() {
    // Same scenario, another value read.
    let mut ws = vec![
        wrong("A", &["1"], &[("s/a", Some("x=1"))]),
        wrong("B", &["2"], &[("s/a", Some("x=2"))]),
    ];
    assert!(alike::find(&mut ws, |_, _| None).is_empty());
    // Same fact on the shared scenario, but B also fails one A passes.
    let mut ws = vec![
        wrong("A", &["1"], &[("s/a", Some("x=1"))]),
        wrong("B", &["2"], &[("s/a", Some("x=1")), ("s/b", Some("z=3"))]),
    ];
    assert!(alike::find(&mut ws, |_, _| None).is_empty());
    // Neither fails anything: passing together is no likeness.
    let mut ws = vec![
        wrong("A", &["1"], &[("s/a", None)]),
        wrong("B", &["2"], &[("s/a", None)]),
    ];
    assert!(alike::find(&mut ws, |_, _| None).is_empty());
}

#[test]
fn groups_are_largest_first() {
    let same = |n: &str, p: &str| wrong(n, &[n], &[(p, Some("f"))]);
    let mut ws = vec![
        same("A", "s/1"),
        same("B", "s/1"),
        same("C", "s/2"),
        same("D", "s/2"),
        same("E", "s/2"),
    ];
    let found = alike::find(&mut ws, |_, _| None);
    let sizes: Vec<usize> = found.iter().map(|g| g.members.len()).collect();
    assert_eq!(sizes, vec![3, 2]);
    assert_eq!(found[0].members, vec![2, 3, 4]);
}

#[test]
fn collect_merges_rows_by_name_and_keeps_a_failure() {
    let ws = alike::collect(
        [
            ("A".to_string(), vec!["1".to_string()]),
            ("A".to_string(), vec!["1".to_string(), "2".to_string()]),
            ("Idle".to_string(), vec!["9".to_string()]),
        ],
        [
            ("A".to_string(), "s/a".to_string(), None),
            ("A".to_string(), "s/a".to_string(), Some("f".to_string())),
        ],
    );
    assert_eq!(ws.len(), 1, "a wrong engine that ran nothing is left out");
    assert_eq!(ws[0].ids, vec!["1", "2"]);
    assert_eq!(ws[0].ran["s/a"].as_deref(), Some("f"));
}
