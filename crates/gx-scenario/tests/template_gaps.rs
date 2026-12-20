//! The gap ranking and the wrong-engine report of the interaction templates on a tiny invented
//! corpus (docs/hld/16-scenarios.md, "Interaction templates"; #6485).

gx_alloc::install!();

use gx_scenario::template::gaps::{self, Family, Gap, Input};
use gx_scenario::template::kills::{self, Report};
use std::collections::{BTreeMap, BTreeSet};

fn fam(fams: &[Family], name: &str) -> usize {
    fams.iter()
        .position(|f| f.name() == name)
        .unwrap_or_else(|| panic!("no family {name}"))
}

fn set(fams: &[Family], names: &[&str]) -> BTreeSet<usize> {
    names.iter().map(|n| fam(fams, n)).collect()
}

#[test]
fn an_ability_joins_families_by_kind_and_a_cite_by_its_longest_section() {
    let fams = gaps::families();
    let kinds: BTreeSet<String> = ["Operation::CreateTokens", "EventSpec::ZoneChange", "Expr::Constant"]
        .iter()
        .map(|k| k.to_string())
        .collect();
    assert_eq!(
        gaps::of_kinds(&fams, &kinds),
        set(&fams, &["111 tokens", "603.6 zone-change triggers"])
    );
    let trample: BTreeSet<String> = ["Keyword::TrampleOverPlaneswalkers".to_string()].into();
    assert_eq!(gaps::of_kinds(&fams, &trample), set(&fams, &["702.19 Trample"]));
    let cited = ["614.1c", "614.5", "702.19b", "702.190", "100.1"];
    assert_eq!(
        gaps::of_cites(&fams, cited),
        set(
            &fams,
            &["614.1c entry replacements", "614 replacement effects", "702.19 Trample"]
        )
    );
}

#[test]
fn pairs_rank_by_precon_slots_then_cards_and_crossed_pairs_are_not_listed() {
    let fams = gaps::families();
    let s = |n: &[&str]| set(&fams, n);
    let (tok, zone, sac, draw) = (
        "111 tokens",
        "603.6 zone-change triggers",
        "701.21 sacrifice",
        "121 draw",
    );
    let cards: BTreeMap<String, Vec<BTreeSet<usize>>> = [
        ("a", vec![s(&[tok, zone]), s(&["702.9 Flying"])]),
        ("b", vec![s(&[tok, zone]), s(&[tok, sac])]),
        ("c", vec![s(&[draw, sac])]),
        // Two abilities that never meet: no pair.
        ("d", vec![s(&[tok]), s(&["702.9 Flying"])]),
    ]
    .into_iter()
    .map(|(id, abs)| (id.to_string(), abs))
    .collect();
    let decks = vec![
        gaps::read_deck("2\ta\tdeck\n1\tb\tdeck\nnot a line\n"),
        gaps::read_deck("1\tc\tcommander\n3\tunknown\tdeck\n1\td\tdeck\n"),
    ];
    assert_eq!(decks[0], vec![(2, "a".to_string()), (1, "b".to_string())]);
    let scenarios = vec![gaps::of_cites(&fams, ["121.1", "701.21a"]), s(&[tok])];
    let cases = vec![("tpl-x".to_string(), gaps::of_cites(&fams, ["111.1", "701.21b"]))];
    let got = gaps::rank(&Input {
        cards: &cards,
        decks: &decks,
        scenarios: &scenarios,
        cases: &cases,
    });
    let gap = |x: &str, y: &str, cards, slots, decks, scenarios, tpl: &[&str]| {
        let (a, b) = (fam(&fams, x).min(fam(&fams, y)), fam(&fams, x).max(fam(&fams, y)));
        Gap {
            a,
            b,
            cards,
            slots,
            decks,
            scenarios,
            templates: tpl.iter().map(|t| t.to_string()).collect(),
        }
    };
    let mut tail = vec![gap(tok, sac, 1, 1, 1, 0, &["tpl-x"]), gap(draw, sac, 1, 1, 1, 1, &[])];
    tail.sort_by_key(|g| (g.a, g.b));
    let mut want = vec![gap(tok, zone, 2, 3, 1, 0, &[])];
    want.extend(tail);
    assert_eq!(got, want);
    let table = gaps::table(&fams, &got, 20);
    assert!(table.starts_with(
        "gaps: 3 pairs held by a compiled card, 1 crossed by a tracked scenario, 1 by a template, 1 uncovered\n"
    ));
    assert!(table.ends_with("| 1 | 111 tokens | 603.6 zone-change triggers | 3 | 1 | 2 |\n"));
}

#[test]
fn a_wrong_engine_is_tried_on_the_cases_citing_its_rules_and_its_own_on_every_case() {
    let cites: Vec<Vec<String>> = [&["616.1"][..], &["613.4b"], &["616.1", "614.5"]]
        .iter()
        .map(|c| c.iter().map(|s| s.to_string()).collect())
        .collect();
    let rows: Vec<(&str, &[&str])> = vec![
        ("One", &["616.1"]),
        ("Elsewhere", &["999.1"]),
        ("Three", &["614.5", "613.4b"]),
        ("One", &["613.4b"]),
        ("Own", &["999.2"]),
        ("Sibling", &["616.2"]),
    ];
    assert_eq!(
        kills::tried(&cites, &rows, &["Own"]),
        vec![
            ("Own", vec![0, 1, 2]),
            ("One", vec![0, 1, 2]),
            ("Three", vec![1, 2]),
            ("Sibling", vec![0, 2]),
        ]
    );
    let rules = ["702.19b", "702.190a", "701.23", "998.4b", "999"].map(kills::rule);
    assert_eq!(rules, ["702.19", "702.190", "701.23", "998", "999"]);
    let order = kills::order(&["614.5"], &cites);
    assert_eq!(order, vec![2, 0, 1]);
    assert_eq!(kills::first_kill(&order, |i| i < 2), Some(0));
    assert_eq!(kills::first_kill(&order, |_| false), None);
    let table = kills::table(&[Report {
        template: "t".to_string(),
        passed: 3,
        tried: 3,
        killed: vec!["One", "Own"],
        untracked: Vec::new(),
    }]);
    assert!(table.starts_with(
        "\nkills: 2 wrong engines killed by a template's case, 0 of them by no tracked scenario\n\n"
    ));
    assert!(table.ends_with("| `t` | 3 | 3 | `One`, `Own` | none |\n"));
}
