//! The `haste-grant` template (docs/hld/16-scenarios.md, "Interaction templates"; #6485): which
//! printed effects grant haste and what they change, which cards are subjects, and, with the card
//! data, its cases on the real engine and on its wrong engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::{Ab, Corpus, Face, Sym};
use gx_scenario::template::haste_grant::{self, Kind, Whose};
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

const CREATURE: &str = r#"{"args":"Creature","kind":"CardType"}"#;
const YOURS: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"}"#;
const OTHER: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}],"kind":"AllOf"}"#;
const RED: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":"Red","kind":"Color"}],"kind":"AllOf"}"#;
const HASTE: &str = r#"{"args":{"kind":"Haste"},"kind":"GrantKeyword"}"#;

fn pump(p: i64, t: i64) -> String {
    format!(r#"{{"args":{{"power":{{"args":{p},"kind":"Constant"}},"toughness":{{"args":{t},"kind":"Constant"}}}},"kind":"Pump"}}"#)
}

fn grant(kw: &str) -> String {
    format!(r#"{{"args":{{"kind":"{kw}"}},"kind":"GrantKeyword"}}"#)
}

#[test]
fn a_filter_reads_all_yours_or_your_other_creatures() {
    assert_eq!(haste_grant::whose(&v(CREATURE)), Some(Whose::Any));
    assert_eq!(haste_grant::whose(&v(YOURS)), Some(Whose::Yours));
    assert_eq!(haste_grant::whose(&v(OTHER)), Some(Whose::OtherYours));
    assert_eq!(haste_grant::whose(&v(RED)), None);
    // A power or mana value cap the plain 2/2 with mana value 2 is under, or not.
    let cap = |prop: &str, n: i64| {
        format!(r#"{{"args":[{CREATURE},{{"args":{{"property":"{prop}","test":{{"args":{{"comparison":"LessOrEqual","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Property"}}],"kind":"AllOf"}}"#)
    };
    assert_eq!(haste_grant::whose(&v(&cap("Power", 4))), Some(Whose::Any));
    assert_eq!(haste_grant::whose(&v(&cap("ManaValue", 2))), Some(Whose::Any));
    assert_eq!(haste_grant::whose(&v(&cap("Power", 1))), None);
}

#[test]
fn the_changes_are_a_fixed_pump_and_quiet_keywords_with_haste() {
    let cs = v(&format!("[{},{HASTE},{}]", pump(3, 1), grant("FirstStrike")));
    let (p, kws) = haste_grant::changes(cs.arr().expect("list")).expect("read");
    assert_eq!((p, kws), ((3, 1), vec!["haste".to_string(), "first-strike".to_string()]));
    // No haste, defender, or a toughness the plain creature cannot keep: not read.
    assert!(haste_grant::changes(v(&format!("[{}]", grant("Trample"))).arr().expect("list")).is_none());
    assert!(haste_grant::changes(v(&format!("[{HASTE},{}]", grant("Defender"))).arr().expect("list")).is_none());
    assert!(haste_grant::changes(v(&format!("[{HASTE},{}]", pump(2, -2))).arr().expect("list")).is_none());
}

/// A target grant body: maybe a steal until end of turn and an untap, then `changes`.
fn body(steal: bool, untap: bool, changes: &str) -> String {
    let t = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let cce = |cs: &str| {
        format!(r#"{{"args":{{"operation":{{"args":{{"affected":{{"Objects":{t}}},"changes":[{cs}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}},"kind":"CreateContinuousEffect"}},"result":1}},"kind":"Effect"}}"#)
    };
    let mut ins = Vec::new();
    if steal {
        ins.push(cce(r#"{"args":{"kind":"AbilityController"},"kind":"SetController"}"#));
    }
    if untap {
        ins.push(format!(r#"{{"args":{{"operation":{{"args":{{"objects":{t},"tapped":false}},"kind":"SetTapped"}},"result":2}},"kind":"Effect"}}"#));
    }
    ins.push(cce(changes));
    format!(r#"{{"instructions":[{}]}}"#, ins.join(","))
}

fn announce(filter: &str) -> String {
    format!(
        r#"{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{filter},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}}"#
    )
}

fn spell(filter: &str, b: &str) -> Ab {
    Ab { kind: "Spell".into(), value: v(&format!(r#"{{"announcement":{},"body":{b}}}"#, announce(filter))) }
}

fn activated(filter: &str, cost: &str) -> Ab {
    let value = v(&format!(
        r#"{{"announcement":{},"body":{},"cost":{{"parts":[{cost}]}},"limits":{{"condition":null,"activators":null,"keyword":null}}}}"#,
        announce(filter),
        body(false, false, HASTE)
    ));
    Ab { kind: "Activated".into(), value }
}

fn stat(filter: &str, changes: &str) -> Ab {
    let value = v(&format!(
        r#"{{"affected":{{"Objects":{{"args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}}}},"changes":[{changes}],"kind":"Ordinary"}}"#
    ));
    Ab { kind: "Static".into(), value }
}

fn face(types: &[&str], abilities: Vec<Ab>, cost: Vec<Sym>) -> Face {
    Face {
        oracle_id: "x".into(),
        types: types.iter().map(|t| t.to_string()).collect(),
        cost,
        abilities,
        ..Face::default()
    }
}

#[test]
fn a_subject_is_a_target_grant_a_steal_or_a_static() {
    let cost = vec![Sym::Generic(1), Sym::Color('R')];
    let g = haste_grant::subject(&face(&["Instant"], vec![spell(CREATURE, &body(false, false, &format!("{},{HASTE}", pump(3, 1))))], cost.clone())).expect("a pump");
    assert_eq!((g.kind, g.whose, g.pump, g.mana.len()), (Kind::Spell, Whose::Any, (3, 1), 2));
    let g = haste_grant::subject(&face(&["Sorcery"], vec![spell(CREATURE, &body(true, true, HASTE))], cost.clone())).expect("a steal");
    assert_eq!((g.kind, g.steal, g.untap), (Kind::Spell, true, true));
    let theirs = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"}],"kind":"AllOf"}"#;
    let g = haste_grant::subject(&face(&["Sorcery"], vec![spell(theirs, &body(true, false, HASTE))], cost.clone())).expect("a steal of theirs");
    assert_eq!((g.whose, g.steal, g.untap), (Whose::Theirs, true, false));
    // A plain grant is never aimed at another player's creature only.
    assert!(haste_grant::subject(&face(&["Sorcery"], vec![spell(theirs, &body(false, false, HASTE))], cost.clone())).is_none());
    // A steal of only your own creatures is no steal the template plays.
    assert!(haste_grant::subject(&face(&["Sorcery"], vec![spell(YOURS, &body(true, true, HASTE))], cost.clone())).is_none());
    let tap = activated(OTHER, r#"{"Mana":[{"Color":"Red"}]},"TapSymbol""#);
    let g = haste_grant::subject(&face(&["Creature"], vec![tap.clone()], vec![])).expect("an activation");
    assert_eq!((g.kind, g.whose, g.mana.clone()), (Kind::Activated, Whose::OtherYours, vec![Sym::Color('R')]));
    let anthem = stat(YOURS, HASTE);
    let idle = activated(YOURS, r#"{"Discard":{}}"#);
    let g = haste_grant::subject(&face(&["Enchantment"], vec![anthem.clone(), idle], vec![])).expect("a static");
    assert_eq!((g.kind, g.whose), (Kind::Static, Whose::Yours));
    // Two acting abilities, a cost it does not pay, an Aura or a planeswalker: no subject.
    assert!(haste_grant::subject(&face(&["Creature"], vec![tap.clone(), activated(YOURS, r#"{"Mana":[{"Color":"Red"}]}"#)], vec![])).is_none());
    assert!(haste_grant::subject(&face(&["Artifact"], vec![activated(YOURS, r#"{"Discard":{}}"#)], vec![])).is_none());
    assert!(haste_grant::subject(&face(&["Planeswalker"], vec![anthem.clone()], vec![])).is_none());
    let mut aura = face(&["Enchantment"], vec![anthem], vec![]);
    aura.subtypes = vec!["Aura".into()];
    assert!(haste_grant::subject(&aura).is_none());
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_haste_grant: no .cards/oracle-grammar; skipped");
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
    let (a, b) = (haste_grant::expand_haste_grant(corpus), haste_grant::expand_haste_grant(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for form in ["-own", "-steal", "-enter", "-leave"] {
        assert!(a.cases.iter().any(|c| c.name.ends_with(form)), "no {form} case");
    }
    for verb in ["cast @s target", "activate @s target", "cast @a target"] {
        assert!(a.cases.iter().any(|c| c.text.contains(verb)), "no case does {verb}");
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
        assert_eq!(*v, Verdict::Pass, "{}\n{}", c.name, c.text);
    }
}

#[test]
fn the_wrong_engine_fails_only_a_creature_taken_with_haste() {
    let Some(corpus) = corpus() else { return };
    let cases = haste_grant::expand_haste_grant(corpus).cases;
    let wrong = run_cases(&cases, &pin(), Mutation::TakenHasteUnread);
    let found: Vec<&str> = (cases.iter().zip(&wrong))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.as_str())
        .collect();
    let steals = cases.iter().filter(|c| c.name.ends_with("-steal")).count();
    assert!(steals > 0 && found.len() == steals, "{} of {steals} steal cases fail: {found:?}", found.len());
    assert!(found.iter().all(|n| n.ends_with("-steal")), "{found:?}");
}
