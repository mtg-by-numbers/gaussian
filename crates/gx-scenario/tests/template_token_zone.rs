//! The `token-zone` template (docs/hld/16-scenarios.md, "Interaction templates"; #6485): the
//! shape it reads from a printed trigger, the forms each shape is played in and whether each
//! fires, and, with the card data, its cases on the real engine and on its wrong engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::Corpus;
use gx_scenario::template::token_zone::{self, Form, Shape, Tok, Who};
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

const SRC: &str = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const OTHER: &str = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}"#;

fn zc(from: &str, to: &str, objs: &str) -> Value {
    v(&format!(r#"{{"ZoneChange":{{"from":{from},"to":{to},"objects":{objs}}}}}"#))
}

fn all(parts: &[&str]) -> String {
    format!(r#"{{"kind":"AllOf","args":[{}]}}"#, parts.join(","))
}

#[test]
fn a_trigger_s_shape_comes_from_its_printed_event() {
    let (bf, gy) = (r#""Battlefield""#, r#""Graveyard""#);
    let owned = all(&[r#"{"kind":"OwnedBy","args":{"kind":"All"}}"#, SRC]);
    assert_eq!(token_zone::event(&zc(bf, gy, SRC)), Some(Shape::Dies));
    assert_eq!(token_zone::event(&zc(bf, gy, &owned)), Some(Shape::Dies));
    assert_eq!(token_zone::event(&zc("null", bf, SRC)), Some(Shape::Enters));
    let leaves = format!(r#"{{"Object":{{"event":"LeavesBattlefield","objects":{SRC}}}}}"#);
    assert_eq!(token_zone::event(&v(&leaves)), Some(Shape::Leaves));
    let mine = r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;
    let nontoken = r#"{"kind":"Not","args":{"kind":"Token"}}"#;
    let watch = all(&[CREATURE, mine, OTHER, nontoken]);
    assert_eq!(token_zone::event(&zc(bf, gy, &watch)), Some(Shape::WatchDies(Who::Yours, Tok::Non)));
    let theirs = r#"{"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;
    let tokens = all(&[CREATURE, theirs, r#"{"kind":"Token"}"#]);
    assert_eq!(token_zone::event(&zc("null", bf, &tokens)), Some(Shape::WatchEnters(Who::Theirs, Tok::Only)));
    assert_eq!(token_zone::event(&zc(bf, gy, CREATURE)), Some(Shape::WatchDies(Who::Any, Tok::Any)));
    // A filter it does not read, a move it does not play, or no creature: no shape.
    let counters = all(&[CREATURE, r#"{"kind":"Counters","args":{"PowerToughness":[1,1]}}"#]);
    assert_eq!(token_zone::event(&zc(bf, gy, &counters)), None);
    assert_eq!(token_zone::event(&zc(gy, bf, SRC)), None);
    assert_eq!(token_zone::watch(&v(r#"{"kind":"CardType","args":"Artifact"}"#)), None);
    // An artifact creature watcher would not hear a plain creature token.
    let art = all(&[CREATURE, r#"{"kind":"CardType","args":"Artifact"}"#]);
    assert_eq!(token_zone::watch(&v(&art)), None);
    let either = r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Artifact"},{"kind":"CardType","args":"Creature"}]}"#;
    assert_eq!(token_zone::watch(&v(either)), Some((Who::Any, Tok::Any)));
}

#[test]
fn each_shape_s_forms_fire_as_the_rules_say() {
    use Form::*;
    // A token's death is a death (CR 700.4); its exile is not, but it still leaves (603.6c).
    assert_eq!(token_zone::forms(Shape::Dies), [(Destroy, true), (Exile, false)]);
    assert_eq!(token_zone::forms(Shape::Leaves), [(Destroy, true), (Exile, true), (Hand, true)]);
    // A token copy an effect makes enters (CR 111.1, 603.6a).
    assert_eq!(token_zone::forms(Shape::Enters), [(Copy, true)]);
    assert_eq!(token_zone::forms(Shape::WatchDies(Who::Any, Tok::Any)), [(Destroy, true)]);
    // A nontoken watcher hears the card and not the token; a token one the other way round.
    assert_eq!(token_zone::forms(Shape::WatchDies(Who::Yours, Tok::Non)), [(Destroy, false), (Card, true)]);
    assert_eq!(token_zone::forms(Shape::WatchEnters(Who::Theirs, Tok::Only)), [(Copy, true), (Card, false)]);
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_token_zone: no .cards/oracle-grammar; skipped");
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
    let (a, b) = (token_zone::expand_token_zone(corpus), token_zone::expand_token_zone(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for form in ["-destroy", "-exile", "-hand", "-copy", "-card"] {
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
fn the_wrong_engine_fails_only_a_token_that_leaves_for_another_zone() {
    let Some(corpus) = corpus() else { return };
    let cases = token_zone::expand_token_zone(corpus).cases;
    let wrong = run_cases(&cases, &pin(), Mutation::TokenLeavingCeasesAtOnce);
    let found: Vec<&str> = (cases.iter().zip(&wrong))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.as_str())
        .collect();
    assert!(!found.is_empty(), "TokenLeavingCeasesAtOnce fails no case");
    assert!(found.iter().all(|n| n.ends_with("-exile") || n.ends_with("-hand")), "{found:?}");
}
