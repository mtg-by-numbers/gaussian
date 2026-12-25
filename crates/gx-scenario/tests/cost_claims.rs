//! Two mana abilities whose costs want the same creature or card (CR 118.3, 118.10, 601.2g,
//! 601.2h; #6653): what a scenario of the group `cost_claims` says does not depend on the order
//! the permanents stand in. Each is played with its battlefield in every order: it passes on the
//! real engine, and it fails at an `[expect]` fact on each wrong engine of the group that names it.
//! The scenarios with real cards need the pinned release; without it they are left out, and it says so.

gx_alloc::install!();

use std::collections::BTreeMap;

use gx_scenario::run::engine::Mutation;
use gx_scenario::run::{CoreEngine, Failure, Outcome, run, run_traced};
use gx_scenario::{dsl, ledger};

/// The wrong engines of the group; the scenarios are those their `SCOPED` rows name.
const GROUP: [&str; 9] = [
    "TwoSacrificeCostsTakeOne",
    "TwoTapCostsTakeOne",
    "TwoDiscardCostsTakeOne",
    "TwoExileCostsTakeOne",
    "CostWithManaTakesWhatIsTaken",
    "TapCostTakesATappedPermanent",
    "SacrificeCostNeedsAnUntappedOne",
    "DiscardCostExilesTheCard",
    "SacrificeCostExilesThePermanent",
];

/// Every order of `lines`.
fn orders(lines: &[&str]) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = vec![vec![]];
    for l in lines {
        let put = |o: Vec<String>| {
            (0..=o.len()).map(move |i| [&o[..i], &[(*l).to_owned()], &o[i..]].concat())
        };
        out = out.into_iter().flat_map(put).collect();
    }
    out
}

/// `text` with its battlefield lines in every order.
fn boards(text: &str) -> Vec<String> {
    let on = |l: &&str| l.starts_with("card p1 battlefield ");
    let order = |o: Vec<String>| {
        let mut o = o.into_iter();
        let line = |l: &str| {
            if on(&l) {
                o.next().unwrap()
            } else {
                l.to_owned()
            }
        };
        text.lines().map(line).collect::<Vec<_>>().join("\n") + "\n"
    };
    orders(&text.lines().filter(on).collect::<Vec<_>>())
        .into_iter()
        .map(order)
        .collect()
}

#[test]
fn every_order_of_the_permanents_gives_the_same_answers() {
    let root = ledger::root().expect("repo root");
    let pin = ledger::inputs(&root).expect("ledger inputs").pin;
    let mut wrong = BTreeMap::<&str, Vec<Mutation>>::new();
    let mut named = 0;
    for (m, _, stems) in Mutation::scoped().filter(|(m, ..)| GROUP.contains(&&*format!("{m:?}"))) {
        named += 1;
        stems
            .iter()
            .for_each(|s| wrong.entry(s).or_default().push(m));
    }
    assert_eq!((named, wrong.len()), (GROUP.len(), 22));
    let release = gx_front::ogram::default_dir().is_some();
    let (mut asked, mut left_out) = (0, 0);
    for (stem, engines) in wrong {
        let path = root.join(format!("scenarios/601/{stem}.scn"));
        let text = std::fs::read_to_string(&path).expect("scenario");
        let real = |l: &str| l.starts_with("def ") && l.contains(" oracle ");
        if !release && text.lines().any(real) {
            eprintln!("cost_claims: no .cards/oracle-grammar; {stem} left out");
            left_out += boards(&text).len();
            continue;
        }
        for text in boards(&text) {
            asked += 1;
            let sc = dsl::parse(&text).unwrap_or_else(|p| panic!("{stem}: {p:?}"));
            assert_eq!(
                run(&sc, &pin, &mut CoreEngine::new()),
                Outcome::Pass,
                "{text}"
            );
            for &m in &engines {
                let got = run_traced(&sc, &pin, &mut CoreEngine::mutant(m));
                assert_eq!(got.1, Some(Failure::Expectation), "{m:?} {got:?}\n{text}");
            }
        }
    }
    assert_eq!(asked + left_out, 440);
}
