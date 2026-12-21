//! The `devotion-cost` template (docs/hld/16-scenarios.md, "Interaction templates"; #6647):
//! the model of devotion it expects from, and, with the card data, its cases on the real
//! engine and on each of its wrong engines.

gx_alloc::install!();

use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::devotion_cost::{self as dc, Board, Count, Subject};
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
        // The hybrid board is played while its symbols are fewer than the generic mana.
        let hybrid = p.hybrid.map(|f| dc::symbols(&f.cost, 'W')).filter(|h| *h < s.generic);
        assert_eq!(of(Board::Hybrid), hybrid);
        // The wrong counts: every seat's symbols, and every colour's (a hybrid symbol twice).
        let by = |b, how| dc::count(&s, &p, b, c, how);
        assert_eq!(by(Board::Theirs(2), Count::AnySeat), Some(1));
        assert_eq!(by(Board::Mixed, Count::AnySeat), Some(2));
        assert_eq!(by(Board::Off, Count::AnyColour), Some(1));
        assert_eq!(by(Board::Mixed, Count::AnyColour), Some(2));
        assert_eq!(by(Board::Hybrid, Count::AnyColour), hybrid.map(|h| 2 * h));
        assert!(dc::overcounts(&s, &p, Board::Off, c, Count::AnyColour));
        assert!(!dc::overcounts(&s, &p, Board::Over, c, Count::AnySeat), "the generic mana is the most taken off");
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
        let hybrid = dc::pieces(corpus, s.colour)
            .is_some_and(|p| p.hybrid.is_some_and(|h| dc::symbols(&h.cost, s.colour) < s.generic));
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

/// The names of the cases `wrong` fails at an `[expect]` fact; any other verdict but a pass
/// (an error, a misfit) fails the test.
fn found(wrong: Mutation) -> Vec<String> {
    let cases = dc::expand_devotion_cost(corpus().expect("card data")).cases;
    let verdicts = run_cases(&cases, &pin(), wrong);
    let mut out = Vec::new();
    for (c, v) in cases.iter().zip(&verdicts) {
        match v {
            Verdict::Pass => {}
            Verdict::Finding(_) => out.push(c.name.clone()),
            other => panic!("{wrong:?} on {}: {other:?}", c.name),
        }
    }
    out
}

/// The names of the cases the model says fail, in case order: `wrong` is asked for each
/// subject, board, seat and pool that is played.
fn predicted(corpus: &Corpus, wrong: impl Fn(&Subject, &dc::Pieces<'_>, Board, usize, bool) -> bool) -> Vec<String> {
    let cases = dc::expand_devotion_cost(corpus).cases;
    let mut out = Vec::new();
    for f in corpus.faces.iter().filter(|f| dc::subject(f).is_some() && corpus.supported(&f.oracle_id)) {
        let s = dc::subject(f).expect("a subject");
        let Some(p) = dc::pieces(corpus, s.colour) else { continue };
        for c in 1..=4 {
            for board in Board::ALL {
                for short in [false, true] {
                    if dc::devotion(&s, &p, board, c).is_some() && wrong(&s, &p, board, c, short) {
                        let pool = if short { "short" } else { "exact" };
                        let word = match board {
                            Board::Empty => "empty".to_string(),
                            Board::One => "one".to_string(),
                            Board::Over => "over".to_string(),
                            Board::Hybrid => "hybrid".to_string(),
                            Board::Off => "off".to_string(),
                            Board::Theirs(k) => format!("theirs{k}"),
                            Board::Mixed => "mixed".to_string(),
                        };
                        out.push(format!("tpl-devotion-cost-{}-c{c}-{word}-{pool}", &f.oracle_id[..8]));
                    }
                }
            }
        }
    }
    // In the order of the cases, and only the cases the expansion kept.
    let order = |n: &String| cases.iter().position(|c| c.name == *n);
    out.retain(|n| order(n).is_some());
    out.sort_by_key(order);
    out
}

#[test]
fn each_wrong_engine_fails_exactly_the_cases_of_its_mistake() {
    let Some(corpus) = corpus() else { return };
    // Nothing taken off: the exact pool no longer pays wherever the caster has devotion;
    // one unit less never pays, as before.
    let ignored = predicted(corpus, |s, p, b, c, short| !short && dc::devotion(s, p, b, c) > Some(0));
    assert!(!ignored.is_empty());
    assert_eq!(found(Mutation::DevotionReductionIgnored), ignored);
    // Every player's permanents: wherever another seat's symbols take more off, one unit
    // less pays, and the exact pool is not emptied.
    let any_seat = predicted(corpus, |s, p, b, c, _| dc::overcounts(s, p, b, c, Count::AnySeat));
    for k in 1..=3 {
        assert!(any_seat.iter().any(|n| n.contains(&format!("-theirs{k}-"))), "no theirs{k} case: {any_seat:?}");
    }
    assert_eq!(found(Mutation::DevotionReadsAnyController), any_seat);
    // Every colour: the same wherever the caster has a symbol of another colour, or a
    // hybrid symbol.
    let any_colour = predicted(corpus, |s, p, b, c, _| dc::overcounts(s, p, b, c, Count::AnyColour));
    for word in ["-off-", "-hybrid-", "-mixed-"] {
        assert!(any_colour.iter().any(|n| n.contains(word)), "no {word} case: {any_colour:?}");
    }
    assert_eq!(found(Mutation::DevotionReductionAnyColour), any_colour);
    println!(
        "template_devotion_cost: cases failed: nothing taken off {}, any seat {}, any colour {}",
        ignored.len(),
        any_seat.len(),
        any_colour.len()
    );
}
