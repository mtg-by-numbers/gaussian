//! The `discard-watch` template (docs/hld/16-scenarios.md, "Interaction templates"; #6647):
//! the discard triggers it reads, and, with the card data, its cases on the real engine and
//! on each of its wrong engines.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::discard_watch::{self as dw, Heard, Out, Play, Subject, Way, Who};
use gx_scenario::template::face::Corpus;
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

fn effect(op: &str) -> String {
    format!(r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{op},"result":0}}}}]}}"#)
}

fn gain(n: i64) -> String {
    effect(&format!(r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Constant","args":{n}}},"players":{YOU}}}}}"#))
}

fn trigger(kind: &str, players: &str, own: bool, body: &str) -> Value {
    v(&format!(
        r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{body},"event":{{"Discard":{{"cards":{{"kind":"Any"}},"grouping":"Card","kind":"{kind}","players":{players},"source_only":{own}}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}"#
    ))
}

#[test]
fn a_discard_event_names_who_whether_cycled_and_whether_its_own_card() {
    let g = gain(1);
    assert_eq!(dw::event(&trigger("Any", YOU, false, &g)), Some((Who::You, false, false)));
    assert_eq!(dw::event(&trigger("Cycling", OPPONENTS, false, &g)), Some((Who::Opponent, true, false)));
    assert_eq!(dw::event(&trigger("Cycling", r#"{"kind":"All"}"#, false, &g)), Some((Who::Any, true, false)));
    assert_eq!(dw::event(&trigger("Any", YOU, true, &g)), Some((Who::You, false, true)));
    // One trigger for all a player's cards, or a named cause: not read.
    let grouped = r#"{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[]},"event":{"Discard":{"cards":{"kind":"Any"},"grouping":"Player","kind":"Any","players":{"kind":"All"},"source_only":false}},"intervening_if":null,"limits":{"per_turn":null,"total":null}}"#;
    assert_eq!(dw::event(&v(grouped)), None);
}

#[test]
fn a_body_is_read_as_one_fact_and_whether_it_is_optional() {
    assert_eq!(dw::out(&v(&gain(3)), true), Some((Out::Life(3), false)));
    let may = format!(r#"{{"instructions":[{{"kind":"Optional","args":{{"body":{},"decider":{{"kind":"AbilityController"}}}}}}]}}"#, gain(2));
    assert_eq!(dw::out(&v(&may), true), Some((Out::Life(2), true)));
    let pump = effect(r#"{"kind":"CreateContinuousEffect","args":{"affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},"changes":[{"kind":"Pump","args":{"power":{"kind":"Constant","args":2},"toughness":{"kind":"Constant","args":0}}}],"duration":"EndOfTurn"}}"#);
    assert_eq!(dw::out(&v(&pump), true), Some((Out::Power(2), false)));
    let each = effect(&format!(r#"{{"kind":"DealDamage","args":{{"additional":[],"amount":{{"kind":"Constant","args":1}},"recipients":{{"kind":"Players","args":{OPPONENTS}}},"rider":null}}}}"#));
    assert_eq!(dw::out(&v(&each), true), Some((Out::Each(1), false)));
    // Damage by a source with lifelink or infect is no plain loss of life.
    assert_eq!(dw::out(&v(&each), false), None);
    let draw = effect(&format!(r#"{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{YOU}}}}}"#));
    assert_eq!(dw::out(&v(&draw), true), None);
}

#[test]
fn a_trigger_fires_for_the_seats_it_names_and_the_way_it_names() {
    let h = |who, cycled| Heard { who, cycled, own: false, out: Out::Life(1), may: false };
    assert!(h(Who::You, false).fires(2, 2, Way::Spell) && !h(Who::You, false).fires(2, 3, Way::Spell));
    assert!(h(Who::Opponent, false).fires(2, 3, Way::Cost) && !h(Who::Opponent, false).fires(2, 2, Way::Cost));
    assert!(h(Who::Any, true).fires(1, 4, Way::Cycled));
    for way in [Way::Spell, Way::Cost] {
        assert!(!h(Who::Any, true).fires(1, 4, way), "{way:?} is no cycling");
    }
    for who in [Who::You, Who::Opponent, Who::Any] {
        assert!(!h(who, false).fires(1, 1, Way::Milled) && !h(who, false).fires(1, 2, Way::Milled));
    }
}

#[test]
fn a_case_names_the_trigger_only_where_the_rule_says_it_triggers() {
    let s = Subject { heard: Heard { who: Who::Opponent, cycled: false, own: false, out: Out::That(2), may: false }, cycling: None };
    let at = |c, d, way| dw::play(&s, 0, &Play { c, d, t: 1, way, flip: false }, "{2}{B}").expect("a case");
    let b = at(1, 3, Way::Spell);
    assert!(b["body"].contains("count p1 stack 1") && b["body"].contains("life p3 18"), "{}", b["body"]);
    let b = at(1, 1, Way::Spell);
    assert!(b["body"].contains("count p1 stack 0\nzone") && b["body"].contains("life p1 20"), "{}", b["body"]);
    let b = at(2, 3, Way::Milled);
    assert!(b["body"].contains("op MILL p3 1") && b["body"].contains("life p3 20"), "{}", b["body"]);
    // A card that hears itself has one seat, and is cycled only by its own cycling cost.
    let own = Subject { heard: Heard { who: Who::You, cycled: true, own: true, out: Out::Tokens(1), may: false }, cycling: None };
    assert!(dw::play(&own, 0, &Play { c: 1, d: 2, t: 1, way: Way::Spell, flip: false }, "{2}{B}").is_none());
    assert!(dw::play(&own, 0, &Play { c: 1, d: 1, t: 1, way: Way::Cycled, flip: false }, "{2}{B}").is_none());
    let b = dw::play(&own, 0, &Play { c: 1, d: 1, t: 2, way: Way::Spell, flip: true }, "{2}{B}").expect("a case");
    assert!(b["body"].contains("count p1 battlefield 0"), "{}", b["body"]);
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_discard_watch: no .cards/oracle-grammar; skipped");
    }
    c.as_ref()
}

fn pin() -> ledger::Pin {
    let root = ledger::root().expect("repo root");
    let ids = std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("cr-ids");
    ledger::Pin::parse(&ids)
}

#[test]
fn the_family_is_the_same_twice_covers_every_seat_pair_and_way_and_passes() {
    let Some(corpus) = corpus() else { return };
    let (a, b) = (dw::expand_discard_watch(corpus), dw::expand_discard_watch(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for c in 1..=4 {
        for d in 1..=4 {
            for way in ["cycled", "spell", "cost", "milled"] {
                let form = format!("-c{c}-d{d}-{way}");
                assert!(a.cases.iter().any(|x| x.name.ends_with(&form)), "no {form} case");
            }
        }
    }
    for form in ["-t1-cycled", "-t2-spell", "-t3-cost", "-t4-milled", "-t3-exiled"] {
        assert!(a.cases.iter().any(|x| x.name.ends_with(form)), "no {form} case");
    }
    // Every class has one card over its whole grid: sixteen pairs of seats (for a card
    // that hears itself, its owner's seat and the turn's seat) and every way it can go.
    let mut grids: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for f in corpus.faces.iter().filter(|f| dw::subject(f).is_some()) {
        let head = format!("tpl-discard-watch-{}-", &f.oracle_id[..8]);
        let of: Vec<&str> = a.cases.iter().filter_map(|x| x.name.strip_prefix(&head)).collect();
        let pairs: std::collections::BTreeSet<&str> = of.iter().filter_map(|n| n.rsplit_once('-')).map(|x| x.0).collect();
        let ways: std::collections::BTreeSet<&str> = of.iter().filter_map(|n| n.rsplit_once('-')).map(|x| x.1).collect();
        let e = grids.entry(dw::class(f)).or_default();
        if pairs.len() == 16 && ways.len() >= 2 && of.len() == 16 * ways.len() {
            *e += 1;
        }
    }
    assert!(grids.len() >= 6, "{grids:?}");
    assert!(grids.values().all(|n| *n >= 1), "a class has no card over the whole grid: {grids:?}");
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
    let cases = dw::expand_discard_watch(corpus().expect("card data")).cases;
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
    // A row with no seat relation: a case fails only where the rule names no trigger.
    let any_seat = found(Mutation::DiscardRowAnySeat);
    assert!(!any_seat.is_empty() && any_seat.iter().all(|n| !n.ends_with("-milled")), "{any_seat:?}");
    // A cycle row with no mark: only a card discarded another way.
    let unmarked = found(Mutation::CycleRowHearsAnyDiscard);
    assert!(!unmarked.is_empty(), "CycleRowHearsAnyDiscard fails no case");
    assert!(unmarked.iter().all(|n| n.ends_with("-spell") || n.ends_with("-cost")), "{unmarked:?}");
    // A card that hears itself, listed on the battlefield: only the cards with a seat for the turn.
    let field = found(Mutation::OwnDiscardRowOnBattlefield);
    assert!(!field.is_empty() && field.iter().all(|n| n.contains("-t") && !n.ends_with("-milled")), "{field:?}");
    // Every move to a graveyard heard as a discard: the milled cards, and the resolved
    // spell put into its owner's graveyard.
    let moved = found(Mutation::DiscardHearsAnyCause);
    assert!(moved.iter().any(|n| n.ends_with("-milled")), "{moved:?}");
    assert!(moved.iter().all(|n| n.ends_with("-milled") || n.ends_with("-spell")), "{moved:?}");
    // A card that hears itself, listed from a graveyard only: every case that cycles it
    // under the exiling replacement effect, and no other.
    let yard = found(Mutation::OwnDiscardHeardFromGraveyardOnly);
    let cases = dw::expand_discard_watch(corpus().expect("card data")).cases;
    let exiled: Vec<String> = cases.iter().filter(|c| c.name.ends_with("-exiled")).map(|c| c.name.clone()).collect();
    assert!(exiled.len() >= 32, "{} exiled cases", exiled.len());
    assert_eq!(yard, exiled);
}
