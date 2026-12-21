//! The `discard-watch` and `discard-own` templates (docs/hld/16-scenarios.md, "Interaction
//! templates"; #6647): the discard triggers they read, the rule they expect from, and, with
//! the card data, their cases on the real engine and on each of their wrong engines.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::discard_watch::{self as dw, Heard, Named, Out, Play, Rule, Subject, Way, Who};
use gx_scenario::template::face::Corpus;
use gx_scenario::template::{Case, Expansion, Verdict, expand, run_cases};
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
fn a_trigger_with_one_target_creature_is_read_with_what_the_creature_gets() {
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let foe = format!(r#"{{"kind":"AllOf","args":[{{"kind":"AnyOf","args":[{creature},{{"kind":"Subtype","args":"Vehicle"}}]}},{{"kind":"ControlledBy","args":{OPPONENTS}}}]}}"#);
    let aimed = |filter: &str, body: &str| {
        v(&format!(
            r#"{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"distribute":null,"filter":{filter},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},"body":{body},"event":{{"Discard":{{"cards":{{"kind":"Any"}},"grouping":"Card","kind":"Cycling","players":{YOU},"source_only":true}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}"#
        ))
    };
    let it = r#"{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;
    let pump = |p: i64, t: i64| {
        effect(&format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{it}}},"changes":[{{"kind":"Pump","args":{{"power":{{"kind":"Constant","args":{p}}},"toughness":{{"kind":"Constant","args":{t}}}}}}}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}"#
        ))
    };
    let any = aimed(creature, &pump(6, 6));
    assert_eq!((dw::aim(&any), dw::event(&any)), (Some(false), Some((Who::You, true, true))));
    let got = dw::aimed_out(any.get("body").expect("body"), false);
    assert_eq!(got, Some((Out::Aimed { power: 6, toughness: 6, foes: false }, false)));
    let theirs = aimed(&foe, &pump(-3, 0));
    assert_eq!(dw::aim(&theirs), Some(true));
    let got = dw::aimed_out(theirs.get("body").expect("body"), true);
    assert_eq!(got, Some((Out::Aimed { power: -3, toughness: 0, foes: true }, false)));
    let counter = effect(&format!(
        r#"{{"kind":"PutCounters","args":{{"placements":[{{"amount":{{"kind":"Constant","args":1}},"kind":{{"PowerToughness":[1,1]}},"recipients":{{"kind":"Objects","args":{it}}},"selection":null}}]}}}}"#
    ));
    let may = format!(r#"{{"instructions":[{{"kind":"Optional","args":{{"body":{counter},"decider":{{"kind":"AbilityController"}}}}}}]}}"#);
    let got = dw::aimed_out(&v(&may), false);
    assert_eq!(got, Some((Out::Aimed { power: 1, toughness: 1, foes: false }, true)));
    // No target, a target that is no creature, a body about another object: not read.
    assert_eq!(dw::aim(&trigger("Cycling", YOU, true, &gain(1))), None);
    assert_eq!(dw::aim(&aimed(r#"{"kind":"CardType","args":"Artifact"}"#, &pump(1, 1))), None);
    assert_eq!(dw::aimed_out(&v(&gain(1)), false), None);
}

#[test]
fn a_case_with_a_target_offers_the_creatures_the_text_allows_and_sizes_the_one_chosen() {
    let heard = |foes| Heard { who: Who::You, cycled: true, own: true, out: Out::Aimed { power: -3, toughness: 0, foes }, may: false };
    let s = |foes| Subject { heard: heard(foes), cycling: Some(Vec::new()) };
    let at = |foes, way, flip| dw::play(&s(foes), 0, &Play { c: 2, d: 2, t: 1, way, flip }, "{2}{B}").expect("a case");
    // Seat 2's own creature, and one each of seats 3 and 4 (the turn is seat 1's).
    let b = at(false, Way::Cycled, false);
    for line in ["card p2 battlefield \"Piece\" as @ally", "card p3 battlefield \"Piece\" as @foe", "card p4 battlefield \"Piece\" as @far"] {
        assert!(b["setup"].contains(line), "{}", b["setup"]);
    }
    let body = &b["body"];
    assert!(body.contains("decision p2 choose\noffered target @foe\noffered target @far\noffered target @ally"), "{body}");
    assert!(body.contains("p2 choose target @foe") && body.contains("stats @foe -1 2\nstats @ally 2 2\nstats @far 2 2"), "{body}");
    // Only an opponent's creature: the controller's own is not offered, and the next case
    // aims at the other opponent's.
    let body = &at(true, Way::Exiled, true)["body"];
    assert!(body.contains("not-offered target @ally") && body.contains("p2 choose target @far"), "{body}");
    assert!(body.contains("stats @far -1 2\nstats @ally 2 2\nstats @foe 2 2"), "{body}");
    // No cycling, no trigger: nothing pends and every creature keeps its size.
    let body = &at(false, Way::Cost, false)["body"];
    assert!(body.contains("events TriggerPend 0") && !body.contains("choose target"), "{body}");
    assert!(body.contains("stats @foe 2 2\nstats @ally 2 2\nstats @far 2 2"), "{body}");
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
fn a_wrong_rule_is_one_change_to_the_rule() {
    let h = |who, cycled, own| Heard { who, cycled, own, out: Out::Life(1), may: false };
    let at = |c, d, t, way| Play { c, d, t, way, flip: false };
    let watcher = h(Who::Opponent, false, false);
    // By the rule a trigger is `fires`, once.
    for way in Way::ALL {
        for (c, d) in [(1, 1), (1, 3), (2, 4)] {
            assert_eq!(watcher.triggers(Rule::Right, &at(c, d, 2, way), true), u32::from(watcher.fires(c, d, way)));
        }
    }
    // No seat on the row: the controller's own discard is heard too.
    assert_eq!(watcher.triggers(Rule::AnySeat, &at(1, 1, 2, Way::Cost), true), 1);
    // No mark on a cycle row: a plain discard is heard.
    let cycle = h(Who::Any, true, false);
    assert_eq!(cycle.triggers(Rule::Right, &at(1, 2, 2, Way::Cost), true), 0);
    assert_eq!(cycle.triggers(Rule::AnyDiscard, &at(1, 2, 2, Way::Cost), true), 1);
    // Every card put into a graveyard: the milled card, and the resolved spell of the
    // seat whose turn it is; a cycle row hears neither.
    assert_eq!(watcher.triggers(Rule::AnyCause, &at(1, 3, 3, Way::Milled), true), 1);
    assert_eq!(watcher.triggers(Rule::AnyCause, &at(1, 3, 3, Way::Spell), true), 2);
    assert_eq!(watcher.triggers(Rule::AnyCause, &at(1, 3, 1, Way::Spell), true), 1);
    assert_eq!(cycle.triggers(Rule::AnyCause, &at(1, 3, 3, Way::Milled), true), 0);
    // A card that hears itself: deaf on the battlefield row, and in exile from a graveyard only.
    let own = h(Who::You, true, true);
    assert_eq!(own.triggers(Rule::Right, &at(2, 2, 3, Way::Exiled), true), 1);
    assert_eq!(own.triggers(Rule::YardOnly, &at(2, 2, 3, Way::Exiled), true), 0);
    assert_eq!(own.triggers(Rule::YardOnly, &at(2, 2, 3, Way::Cycled), true), 1);
    assert_eq!(own.triggers(Rule::OwnOnBattlefield, &at(2, 2, 3, Way::Cycled), true), 0);
}

/// One of the two templates: its expander and the plays of its cases.
type Family = (fn(&Corpus) -> Expansion, fn(&Corpus) -> Vec<Named>);
const WATCH: Family = (dw::expand_discard_watch, dw::plays_watch);
const OWN: Family = (dw::expand_discard_own, dw::plays_own);

/// The family is the same twice, each case has its play, no name is used twice, every
/// definition is a real card, and every case passes on the real engine.
fn passes(corpus: &Corpus, (expand_of, plays_of): Family) -> Vec<Case> {
    let (a, b) = (expand_of(corpus), expand_of(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    let plays = plays_of(corpus);
    assert_eq!(plays.iter().map(|n| &n.name).collect::<Vec<_>>(), a.cases.iter().map(|c| &c.name).collect::<Vec<_>>());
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
    a.cases
}

/// Every class of the family has one card over its whole grid: sixteen pairs of seats (for
/// a card that hears itself, its owner's seat and the turn's seat) and every way it can go.
fn whole_grids(corpus: &Corpus, template: &str, own: bool, cases: &[Case]) -> std::collections::BTreeMap<String, usize> {
    let mut grids: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for f in corpus.faces.iter().filter(|f| dw::subject(f).is_some_and(|s| s.heard.own == own)) {
        let head = format!("tpl-{template}-{}-", &f.oracle_id[..8]);
        let of: Vec<&str> = cases.iter().filter_map(|x| x.name.strip_prefix(&head)).collect();
        let pairs: std::collections::BTreeSet<&str> = of.iter().filter_map(|n| n.rsplit_once('-')).map(|x| x.0).collect();
        let ways: std::collections::BTreeSet<&str> = of.iter().filter_map(|n| n.rsplit_once('-')).map(|x| x.1).collect();
        let e = grids.entry(dw::class(f)).or_default();
        if pairs.len() == 16 && ways.len() >= 2 && of.len() == 16 * ways.len() {
            *e += 1;
        }
    }
    grids
}

#[test]
fn the_watchers_are_the_same_twice_cover_every_seat_pair_and_way_and_pass() {
    let Some(corpus) = corpus() else { return };
    let cases = passes(corpus, WATCH);
    for c in 1..=4 {
        for d in 1..=4 {
            for way in ["cycled", "spell", "cost", "milled"] {
                let form = format!("-c{c}-d{d}-{way}");
                assert!(cases.iter().any(|x| x.name.ends_with(&form)), "no {form} case");
            }
        }
    }
    let grids = whole_grids(corpus, "discard-watch", false, &cases);
    assert!(grids.len() >= 4, "{grids:?}");
    assert!(grids.values().all(|n| *n >= 1), "a class has no card over the whole grid: {grids:?}");
}

#[test]
fn the_cards_that_hear_themselves_are_the_same_twice_cover_every_seat_turn_and_way_and_pass() {
    let Some(corpus) = corpus() else { return };
    let cases = passes(corpus, OWN);
    for c in 1..=4 {
        for t in 1..=4 {
            for way in ["cycled", "spell", "cost", "milled", "exiled"] {
                let form = format!("-c{c}-t{t}-{way}");
                assert!(cases.iter().any(|x| x.name.ends_with(&form)), "no {form} case");
            }
        }
    }
    let grids = whole_grids(corpus, "discard-own", true, &cases);
    assert!(grids.len() >= 2, "{grids:?}");
    assert!(grids.values().all(|n| *n >= 1), "a class has no card over the whole grid: {grids:?}");
}

/// The names of the cases `wrong` fails at an `[expect]` fact; any other verdict but a pass
/// (an error, a misfit) fails the test.
fn found(corpus: &Corpus, (expand_of, _): Family, wrong: Mutation) -> Vec<String> {
    let cases = expand_of(corpus).cases;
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

/// The names of the cases in which a trigger decided by `rule` triggers another number of
/// times than the rule says: the cases a wrong engine with that one mistake fails.
fn predicted(corpus: &Corpus, (_, plays_of): Family, rule: Rule) -> Vec<String> {
    let differs = |n: &Named| {
        let (h, cycling) = (&n.subject.heard, !n.subject.heard.own || n.subject.cycling.is_some());
        h.triggers(rule, &n.play, cycling) != h.triggers(Rule::Right, &n.play, cycling)
    };
    plays_of(corpus).iter().filter(|n| differs(n)).map(|n| n.name.clone()).collect()
}

#[test]
fn each_wrong_engine_fails_exactly_the_watcher_cases_of_its_mistake() {
    let Some(corpus) = corpus() else { return };
    for (wrong, rule) in [
        (Mutation::DiscardRowAnySeat, Rule::AnySeat),
        (Mutation::CycleRowHearsAnyDiscard, Rule::AnyDiscard),
        (Mutation::DiscardHearsAnyCause, Rule::AnyCause),
    ] {
        let want = predicted(corpus, WATCH, rule);
        assert!(!want.is_empty(), "{wrong:?} fails no case");
        assert_eq!(found(corpus, WATCH, wrong), want, "{wrong:?}");
    }
    // The mistakes about a card that hears itself change no watcher.
    for rule in [Rule::OwnOnBattlefield, Rule::YardOnly] {
        assert!(predicted(corpus, WATCH, rule).is_empty());
    }
}

#[test]
fn each_wrong_engine_fails_exactly_the_own_card_cases_of_its_mistake() {
    let Some(corpus) = corpus() else { return };
    for (wrong, rule) in [
        (Mutation::CycleRowHearsAnyDiscard, Rule::AnyDiscard),
        (Mutation::OwnDiscardRowOnBattlefield, Rule::OwnOnBattlefield),
        (Mutation::DiscardHearsAnyCause, Rule::AnyCause),
        (Mutation::OwnDiscardHeardFromGraveyardOnly, Rule::YardOnly),
    ] {
        let want = predicted(corpus, OWN, rule);
        assert!(!want.is_empty(), "{wrong:?} fails no case");
        assert_eq!(found(corpus, OWN, wrong), want, "{wrong:?}");
    }
    // A card that hears itself has one seat: a row with no seat changes nothing.
    assert!(predicted(corpus, OWN, Rule::AnySeat).is_empty());
    assert!(found(corpus, OWN, Mutation::DiscardRowAnySeat).is_empty());
}
