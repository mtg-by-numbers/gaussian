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

/// Two wrong engines alike on `s/a`, with `C` apart.
fn trio() -> Vec<Wrong> {
    vec![
        wrong("A", &["1"], &[("s/a", Some("x=1"))]),
        wrong("B", &["2"], &[("s/a", Some("x=1"))]),
        wrong("C", &["3"], &[("s/a", Some("x=2"))]),
    ]
}

#[test]
fn the_list_silences_a_pair_in_either_order() {
    let mut ws = trio();
    let pairs = alike::pairs(&mut ws, |_, _| None);
    assert_eq!(pairs.len(), 1);
    let (open, stale) = alike::unlisted(&ws, &pairs, &[]);
    assert_eq!((open.len(), stale.len()), (1, 0), "an unlisted pair is open");
    for text in ["A B one adds, one clears\n", "B A the same, reversed\n"] {
        let (listed, problems) = alike::parse_listed(text, "f");
        assert!(problems.is_empty(), "{problems:?}");
        let (open, stale) = alike::unlisted(&ws, &pairs, &listed);
        assert!(open.is_empty() && stale.is_empty(), "{open:?} {stale:?}");
    }
}

#[test]
fn a_listed_line_whose_pair_is_gone_is_an_error() {
    let mut ws = trio();
    let pairs = alike::pairs(&mut ws, |_, _| None);
    let (listed, _) = alike::parse_listed("A B kept\nA C now apart\nA Gone no such engine\n", "f");
    let (open, stale) = alike::unlisted(&ws, &pairs, &listed);
    assert!(open.is_empty());
    assert_eq!(stale.len(), 2, "{stale:?}");
    assert!(stale[0].starts_with("f:2:") && stale[0].contains("no longer alike"));
    assert!(stale[1].starts_with("f:3:") && stale[1].contains("is gone"));
}

#[test]
fn the_list_wants_two_names_and_a_reason_once() {
    let text = "# c\n\nA B ok\nA\nA A why\nA B again\nC D\n";
    let (listed, problems) = alike::parse_listed(text, "f");
    assert_eq!(listed.len(), 1);
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(problems[2].contains("listed twice") && problems[2].starts_with("f:6:"));
}

/// Eight groups of wrong engines, each with one planted copy pair on scenarios the
/// other of the pair was not run on, and a decoy that fails the same first fact but
/// differs elsewhere. Run over several threads, `pairs_par` finds every
/// planted pair and the same pairs, run for run, as the one-by-one `pairs`.
#[test]
fn a_planted_copy_in_each_thread_group_is_found() {
    let build = || {
        let mut ws = Vec::new();
        for g in 0..8 {
            let (a, b, d) = (format!("A{g}"), format!("B{g}"), format!("D{g}"));
            let (s0, s1, s2) = (format!("s/{g}/0"), format!("s/{g}/1"), format!("s/{g}/2"));
            ws.push(wrong(&a, &[&a], &[(&s0, Some("p=1")), (&s1, None)]));
            ws.push(wrong(&b, &[&b], &[(&s0, Some("p=1")), (&s2, Some("q=1"))]));
            ws.push(wrong(&d, &[&d], &[(&s0, Some("p=1")), (&s2, None)]));
        }
        ws
    };
    // A is run on s/g/2 (fails q) and B on s/g/1 (passes): a copy. D passes s/g/2: not.
    let row = |w: &str, p: &str| match (w.as_bytes()[0], p.rsplit('/').next()) {
        (b'A', Some("2")) => Some("q=1".to_string()),
        _ => None,
    };
    let mut ws = build();
    let found = alike::pairs_par(&mut ws, 4, row);
    let names: Vec<(&str, &str)> = found
        .iter()
        .map(|&((i, j), _)| (ws[i].name.as_str(), ws[j].name.as_str()))
        .collect();
    let want: Vec<(String, String)> = (0..8).map(|g| (format!("A{g}"), format!("B{g}"))).collect();
    for (a, b) in &want {
        assert!(names.contains(&(a.as_str(), b.as_str())), "{a} {b} missing: {names:?}");
    }
    assert_eq!(found.len(), 8, "the decoys are no pair: {names:?}");
    let mut seq = build();
    let by_one = alike::pairs(&mut seq, row);
    assert_eq!(found, by_one);
    assert_eq!(ws, seq, "the same runs, in whatever order");
}

/// `pairs_stopping` finds the pairs `pairs_par` finds and makes no run it does not,
/// over 40 wrong engines whose facts on 12 scenarios often agree; the decoys cost it less.
#[test]
fn stopping_at_the_first_difference_finds_the_same_pairs() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    // Engine `e` fails scenario `s` on a fact that engines of one `e % 7` share, but every
    // fifth engine also differs on the last scenarios.
    let row = |w: &str, p: &str| {
        let e: usize = w[1..].parse().expect("engine number");
        let s: usize = p[2..].parse().expect("scenario number");
        let odd = usize::from(e.is_multiple_of(5) && s > 8);
        (!(e % 7 + s).is_multiple_of(3)).then(|| format!("f={}", (e % 7) * s + odd))
    };
    let build = || {
        let one = |e: usize| {
            let name = format!("E{e:02}");
            let ran: Vec<(String, Option<String>)> = (0..12)
                .filter(|s| *s == 1 || (e + s).is_multiple_of(4))
                .map(|s| (format!("s/{s:02}"), row(&name, &format!("s/{s:02}"))))
                .collect();
            let ran: Vec<(&str, Option<&str>)> =
                ran.iter().map(|(p, f)| (p.as_str(), f.as_deref())).collect();
            wrong(&name, &[&name], &ran)
        };
        (0..40).map(one).collect::<Vec<Wrong>>()
    };
    let (all, few) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let counted = |n: &AtomicUsize, w: &str, p: &str| {
        n.fetch_add(1, Relaxed);
        row(w, p)
    };
    let (mut a, mut b) = (build(), build());
    let whole = alike::pairs_par(&mut a, 4, |w, p| counted(&all, w, p));
    let stopped = alike::pairs_stopping(&mut b, 4, |w, p| counted(&few, w, p));
    assert!(!whole.is_empty(), "some engines are alike");
    assert_eq!(whole, stopped);
    assert!(few.load(Relaxed) < all.load(Relaxed), "{few:?} of {all:?} runs");
    for (x, y) in b.iter().zip(&a) {
        for (p, f) in &x.ran {
            assert_eq!(y.ran.get(p), Some(f), "{} on {p}", x.name);
        }
    }
}
