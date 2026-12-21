//! The `draw-sac` template (docs/hld/16-scenarios.md, "Interaction templates"; #6485): the
//! draw outlets it reads, and, with the card data, its cases on the real engine and on its
//! wrong engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::draw_sac;
use gx_scenario::template::face::Corpus;
use gx_scenario::template::token_zone::Tok;
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

const DRAW: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{"amount":{"kind":"Constant","args":2},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}"#;
const GAIN: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"amount":{"kind":"Constant","args":2},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}"#;
const ITSELF: &str = r#"{"Sacrifice":{"objects":{"kind":"One","args":{"kind":"Source"}}}}"#;
const NONTOKEN: &str = r#"{"Sacrifice":{"choose":{"Exactly":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Not","args":{"kind":"Token"}}]}}}}}"#;

fn activated(body: &str, parts: &[&str]) -> Value {
    v(&format!(
        r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{body},"cost":{{"parts":[{}]}},"limits":{{"condition":null,"activators":null}}}}"#,
        parts.join(",")
    ))
}

#[test]
fn a_draw_outlet_sacrifices_itself_or_what_its_filter_takes() {
    let o = draw_sac::outlet_ab(&activated(DRAW, &[r#"{"Mana":[{"Generic":1}]}"#, ITSELF])).expect("itself");
    assert!(o.takes.is_none() && o.draws == 2 && o.mana.len() == 1);
    let o = draw_sac::outlet_ab(&activated(DRAW, &[r#""TapSymbol""#, NONTOKEN])).expect("a nontoken creature");
    assert_eq!((o.takes.map(|t| t.tok), o.draws), (Some(Tok::Non), 2));
    // No draw, two sacrifices, or no sacrifice at all: no draw outlet.
    assert!(draw_sac::outlet_ab(&activated(GAIN, &[ITSELF])).is_none());
    assert!(draw_sac::outlet_ab(&activated(GAIN, &[NONTOKEN])).is_none());
    assert!(draw_sac::outlet_ab(&activated(DRAW, &[ITSELF, ITSELF])).is_none());
    assert!(draw_sac::outlet_ab(&activated(DRAW, &[r#""TapSymbol""#])).is_none());
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_draw_sac: no .cards/oracle-grammar; skipped");
    }
    c.as_ref()
}

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

#[test]
fn the_family_is_the_same_twice_names_cards_by_id_and_passes() {
    let Some(corpus) = corpus() else { return };
    let (a, b) = (draw_sac::expand_draw_sac(corpus), draw_sac::expand_draw_sac(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for form in ["-full", "-empty", "-short", "-replaced", "-cost-full", "-edict-replaced"] {
        assert!(a.cases.iter().any(|c| c.name.ends_with(form)), "no {form} case");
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

#[test]
fn the_wrong_engine_fails_only_a_replaced_draw_of_several_on_an_empty_library() {
    let Some(corpus) = corpus() else { return };
    let cases = draw_sac::expand_draw_sac(corpus).cases;
    let wrong = run_cases(&cases, &pin(), Mutation::ReplacedEmptyDrawEndsDraws);
    let found: Vec<&str> = (cases.iter().zip(&wrong))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.as_str())
        .collect();
    assert!(!found.is_empty(), "ReplacedEmptyDrawEndsDraws fails no case");
    // The stand-in's second life never comes: only a replaced draw of two or more.
    assert!(found.iter().all(|n| n.ends_with("-replaced")), "{found:?}");
}
