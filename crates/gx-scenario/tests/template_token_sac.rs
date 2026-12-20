//! The `token-sac` template (docs/hld/16-scenarios.md, "Interaction templates"; #6485): what a
//! printed sacrifice takes, the outlets and edicts it reads, and, with the card data, its cases
//! on the real engine and on its wrong engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::{Ab, Corpus, Face, Sym};
use gx_scenario::template::token_sac::{self, Edicted, Takes};
use gx_scenario::template::token_zone::Tok;
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const OTHER: &str = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}"#;
const NONTOKEN: &str = r#"{"kind":"Not","args":{"kind":"Token"}}"#;

fn objs(filter: &str) -> Value {
    v(&format!(
        r#"{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{filter}}}}}"#
    ))
}

fn all(parts: &[&str]) -> String {
    format!(r#"{{"kind":"AllOf","args":[{}]}}"#, parts.join(","))
}

#[test]
fn a_sacrifice_s_filter_gives_its_types_another_and_token() {
    let t = token_sac::takes(&objs(CREATURE)).expect("a creature");
    assert_eq!(t, Takes { types: vec!["Creature".into()], other: false, tok: Tok::Any });
    assert!(t.creature(true) && t.creature(false));
    let t = token_sac::takes(&objs(&all(&[CREATURE, OTHER, NONTOKEN]))).expect("another nontoken creature");
    assert!(t.other && t.tok == Tok::Non && !t.creature(true) && t.creature(false));
    let t = token_sac::takes(&objs(r#"{"kind":"Token"}"#)).expect("a token");
    assert!(t.types.is_empty() && t.creature(true) && !t.creature(false));
    let either = r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Artifact"},{"kind":"CardType","args":"Creature"}]}"#;
    assert_eq!(token_sac::takes(&objs(either)).map(|t| t.types.len()), Some(2));
    // A filter it does not read, no creature, or two types that must both hold: nothing.
    assert_eq!(token_sac::takes(&objs(r#"{"kind":"Subtype","args":"Food"}"#)), None);
    assert_eq!(token_sac::takes(&objs(r#"{"kind":"CardType","args":"Land"}"#)), None);
    let art = r#"{"kind":"CardType","args":"Artifact"}"#;
    assert_eq!(token_sac::takes(&objs(&all(&[CREATURE, art]))), None);
}

fn sac(filter: &str) -> String {
    format!(r#"{{"Sacrifice":{{"choose":{{"Exactly":{{"kind":"Constant","args":1}}}},"objects":{}}}}}"#, objs_text(filter))
}

fn objs_text(filter: &str) -> String {
    format!(r#"{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{filter}}}}}"#)
}

const GAIN: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"amount":{"kind":"Constant","args":2},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}"#;

fn activated(parts: &[&str]) -> Value {
    v(&format!(
        r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{GAIN},"cost":{{"parts":[{}]}},"limits":{{"condition":null,"activators":null}}}}"#,
        parts.join(",")
    ))
}

#[test]
fn an_outlet_is_one_sacrifice_beside_mana_and_a_tap() {
    let o = token_sac::outlet_ab(&activated(&[r#"{"Mana":[{"Color":"Black"}]}"#, r#""TapSymbol""#, &sac(CREATURE)]))
        .expect("an outlet");
    assert_eq!((o.mana.len(), o.takes.tok), (1, Tok::Any));
    // No sacrifice, two of them, or a cost it does not pay: no outlet.
    assert!(token_sac::outlet_ab(&activated(&[r#""TapSymbol""#])).is_none());
    assert!(token_sac::outlet_ab(&activated(&[&sac(CREATURE), &sac(CREATURE)])).is_none());
    assert!(token_sac::outlet_ab(&activated(&[&sac(CREATURE), r#"{"Discard":{}}"#])).is_none());
}

fn spell(players: &str, targets: &str, filter: &str) -> Face {
    let op = format!(
        r#"{{"kind":"Sacrifice","args":{{"choose":{{"AsManyAsCan":{{"kind":"Constant","args":1}}}},"objects":{},"players":{players}}}}}"#,
        objs_text(filter)
    );
    let value = v(&format!(
        r#"{{"announcement":{{"modes":null,"targets":[{targets}]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{op}}}}}]}}}}"#
    ));
    Face {
        oracle_id: "x".into(),
        types: vec!["Sorcery".into()],
        supertypes: vec![],
        subtypes: vec![],
        cost: vec![Sym::Generic(1), Sym::Color('B')],
        size: None,
        colours: vec!['B'],
        keywords: vec![],
        abilities: vec![Ab { kind: "Spell".into(), value }],
    }
}

#[test]
fn an_edict_names_who_sacrifices_and_what() {
    let target = r#"{"kind":"Player","players":{"kind":"All"},"filter":{"kind":"Any"},"count":{"Exactly":{"kind":"Constant","args":1}}}"#;
    let one = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
    assert_eq!(token_sac::edict(&spell(one, target, CREATURE)).map(|e| e.0), Some(Edicted::Target));
    assert_eq!(token_sac::edict(&spell(r#"{"kind":"All"}"#, "", CREATURE)).map(|e| e.0), Some(Edicted::Each));
    let opps = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    let e = token_sac::edict(&spell(opps, "", &all(&[CREATURE, NONTOKEN]))).expect("each opponent, nontoken");
    assert_eq!((e.0, e.1.tok), (Edicted::Opponents, Tok::Non));
    // A target player with no target, or "another" in an edict: not read.
    assert!(token_sac::edict(&spell(one, "", CREATURE)).is_none());
    assert!(token_sac::edict(&spell(r#"{"kind":"All"}"#, "", &all(&[CREATURE, OTHER]))).is_none());
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_token_sac: no .cards/oracle-grammar; skipped");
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
    let (a, b) = (token_sac::expand_token_sac(corpus), token_sac::expand_token_sac(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for form in ["-token", "-card", "-cost", "-edict", "-cost-card"] {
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
fn the_wrong_engine_fails_only_a_token_sacrificed_as_a_cost() {
    let Some(corpus) = corpus() else { return };
    let cases = token_sac::expand_token_sac(corpus).cases;
    let wrong = run_cases(&cases, &pin(), Mutation::CostSacrificedTokenSkipsDying);
    let found: Vec<&str> = (cases.iter().zip(&wrong))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.as_str())
        .collect();
    assert!(!found.is_empty(), "CostSacrificedTokenSkipsDying fails no case");
    assert!(found.iter().all(|n| n.ends_with("-cost")), "{found:?}");
}
