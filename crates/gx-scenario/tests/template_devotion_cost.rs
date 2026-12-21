//! The `devotion-cost` template (docs/hld/16-scenarios.md, "Interaction templates"; #6647):
//! the model of devotion it expects from, and, with the card data, its cases on the real
//! engine and on each of its wrong engines.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::devotion_cost::{self as dc, Board, Subject};
use gx_scenario::template::face::{Corpus, Sym};
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

#[test]
fn a_symbol_counts_for_its_colour_and_a_hybrid_symbol_once() {
    let cost = [Sym::Generic(3), Sym::Color('W'), Sym::Hybrid('G', 'W'), Sym::Hybrid('W', 'U'), Sym::Color('B')];
    assert_eq!(dc::symbols(&cost, 'W'), 3);
    assert_eq!(dc::symbols(&cost, 'G'), 1);
    assert_eq!(dc::symbols(&cost, 'B'), 1);
    assert_eq!(dc::symbols(&cost, 'R'), 0);
    assert_eq!(dc::symbols(&[Sym::Generic(7), Sym::X], 'W'), 0);
}

fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_devotion_cost: no .cards/oracle-grammar; skipped");
    }
    c.as_ref()
}

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

#[test]
fn only_the_casters_symbols_of_the_colour_count_on_every_board() {
    let Some(corpus) = corpus() else { return };
    let s = Subject { colour: 'W', generic: 3, coloured: 2, targets: false };
    let p = dc::pieces(corpus, 'W').expect("pieces for white");
    assert_eq!(dc::symbols(&p.one.cost, 'W'), 1);
    assert_eq!(dc::symbols(&p.off.cost, 'W'), 0);
    for c in 1..=4 {
        let of = |b| dc::devotion(&s, &p, b, c);
        assert_eq!(of(Board::Empty), Some(0));
        assert_eq!(dc::devotion(&Subject { targets: true, ..s }, &p, Board::Empty, c), None);
        assert_eq!(of(Board::One), Some(1));
        assert_eq!(of(Board::Over), Some(4), "one more than the generic mana");
        assert_eq!(of(Board::Off), Some(0));
        assert_eq!(of(Board::Mixed), Some(1));
        for k in 1..=3 {
            assert_eq!(of(Board::Theirs(k)), Some(0));
        }
        let hybrid = p.hybrid.map(|f| dc::symbols(&f.cost, 'W'));
        assert_eq!(of(Board::Hybrid), hybrid);
    }
}

#[test]
fn the_family_is_the_same_twice_covers_every_seat_and_board_and_passes() {
    let Some(corpus) = corpus() else { return };
    let (a, b) = (dc::expand_devotion_cost(corpus), dc::expand_devotion_cost(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    // Every subject is played at every seat, on every board the release has pieces for,
    // with the exact pool and with one unit less.
    let subjects: Vec<_> = corpus.faces.iter().filter(|f| dc::subject(f).is_some() && corpus.supported(&f.oracle_id)).collect();
    assert!(subjects.len() >= 3, "{} subjects", subjects.len());
    for f in &subjects {
        let head = format!("tpl-devotion-cost-{}-", &f.oracle_id[..8]);
        let s = dc::subject(f).expect("a subject");
        let hybrid = dc::pieces(corpus, s.colour).is_some_and(|p| p.hybrid.is_some());
        for c in 1..=4 {
            for board in ["empty", "one", "over", "hybrid", "off", "theirs1", "theirs2", "theirs3", "mixed"] {
                for pool in ["exact", "short"] {
                    let name = format!("{head}c{c}-{board}-{pool}");
                    let there = a.cases.iter().any(|x| x.name == name);
                    let played = match board {
                        "hybrid" => hybrid,
                        "empty" => !s.targets,
                        _ => true,
                    };
                    assert_eq!(there, played, "{name}");
                }
            }
        }
    }
    let mut names: Vec<&str> = a.cases.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.cases.len(), "a name is used twice");
    for c in &a.cases {
        assert!(c.text.lines().filter(|l| l.starts_with("def ")).all(|l| l.contains("\" oracle ")), "{}", c.text);
    }
    let verdicts = run_cases(&a.cases, &pin(), Mutation::None);
    for (c, v) in a.cases.iter().zip(&verdicts) {
        assert_eq!(*v, Verdict::Pass, "{}", c.name);
    }
}

/// The names of the cases `wrong` fails at an `[expect]` fact.
fn found(wrong: Mutation) -> Vec<String> {
    let cases = dc::expand_devotion_cost(corpus().expect("card data")).cases;
    let verdicts = run_cases(&cases, &pin(), wrong);
    (cases.iter().zip(&verdicts))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.clone())
        .collect()
}

#[test]
fn each_wrong_engine_fails_the_cases_of_its_mistake_and_no_other() {
    if corpus().is_none() {
        return;
    }
    let board = |n: &str, words: &[&str]| words.iter().any(|w| n.contains(&format!("-{w}-")));
    // Nothing taken off: the exact pool no longer pays wherever the caster has devotion.
    let ignored = found(Mutation::DevotionReductionIgnored);
    assert!(!ignored.is_empty(), "DevotionReductionIgnored fails no case");
    assert!(ignored.iter().all(|n| n.ends_with("-exact") && board(n, &["one", "over", "hybrid", "mixed"])), "{ignored:?}");
    // Every player's permanents: one unit less pays wherever another seat has a symbol.
    let any_seat = found(Mutation::DevotionReadsAnyController);
    assert!(!any_seat.is_empty(), "DevotionReadsAnyController fails no case");
    assert!(any_seat.iter().all(|n| n.ends_with("-short") && board(n, &["theirs1", "theirs2", "theirs3", "mixed"])), "{any_seat:?}");
    for k in 1..=3 {
        assert!(any_seat.iter().any(|n| n.contains(&format!("-theirs{k}-"))), "no theirs{k} case: {any_seat:?}");
    }
    // Every colour: one unit less pays wherever the caster has a symbol of another colour.
    let any_colour = found(Mutation::DevotionReductionAnyColour);
    assert!(!any_colour.is_empty(), "DevotionReductionAnyColour fails no case");
    assert!(any_colour.iter().all(|n| n.ends_with("-short") && board(n, &["off", "hybrid", "mixed"])), "{any_colour:?}");
    assert!(any_colour.iter().any(|n| n.contains("-off-")), "{any_colour:?}");
}
