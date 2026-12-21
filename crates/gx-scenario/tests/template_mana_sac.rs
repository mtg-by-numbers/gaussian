//! The `mana-sac` template (docs/hld/16-scenarios.md, "Interaction templates"; #6485): the mana
//! abilities and Treasure recipes it reads, and, with the card data, its cases on the real engine
//! and on its wrong engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::{Corpus, Sym};
use gx_scenario::template::mana_sac::{self, Adds, Sac};
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const SELF: &str = r#"{"Sacrifice":{"choose":null,"objects":{"kind":"One","args":{"kind":"Source"}}}}"#;
const CREATURE: &str = r#"{"Sacrifice":{"choose":{"Exactly":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"CardType","args":"Creature"}}}}}"#;

fn one(n: i64, colour: &str) -> String {
    format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":{n}}},"color":"{colour}"}}}}"#)
}

fn any_colour() -> String {
    let xs: Vec<String> = ["White", "Blue", "Black", "Red", "Green"].iter().map(|c| one(1, c)).collect();
    format!(r#"{{"ChooseOne":[{}]}}"#, xs.join(","))
}

/// An activated ability with costs `parts` that adds `mana` for `players`.
fn ability(parts: &str, mana: &str, players: &str) -> String {
    format!(
        r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"AddMana","args":{{"mana":{mana},"players":{players},"restriction":null}}}}}}}}]}},"cost":{{"parts":[{parts}]}},"limits":{{"condition":null,"activators":null}}}}"#
    )
}

#[test]
fn the_mana_an_ability_adds_is_read_in_units_and_whether_a_colour_is_chosen() {
    assert_eq!(mana_sac::adds(&v(&one(2, "Colorless"))), Some(Adds { units: 2, choice: false }));
    let both = format!(r#"{{"All":[{},{}]}}"#, one(1, "Blue"), one(1, "Red"));
    assert_eq!(mana_sac::adds(&v(&both)), Some(Adds { units: 2, choice: false }));
    assert_eq!(mana_sac::adds(&v(&any_colour())), Some(Adds { units: 1, choice: true }));
    let rep = |c: &str| format!(r#"{{"Repeat":{{"amount":{{"kind":"Constant","args":3}},"choice":"{c}","production":{}}}}}"#, any_colour());
    assert_eq!(mana_sac::adds(&v(&rep("Once"))), Some(Adds { units: 3, choice: true }));
    assert_eq!(mana_sac::adds(&v(&rep("EachUnit"))), Some(Adds { units: 3, choice: true }));
    // A count that is not fixed: not read.
    assert!(mana_sac::adds(&v(r#"{"DifferentColors":2}"#)).is_none());
}

#[test]
fn an_outlet_sacrifices_itself_or_one_permanent_its_filter_takes() {
    let own = mana_sac::outlet_ab(&v(&ability(&format!(r#""TapSymbol",{SELF}"#), &any_colour(), YOU))).expect("self");
    assert_eq!((own.sac, own.adds), (Sac::Source, Adds { units: 1, choice: true }));
    let paid = format!(r#"{{"Mana":[{{"Generic":1}}]}},{CREATURE}"#);
    let filtered = mana_sac::outlet_ab(&v(&ability(&paid, &one(2, "Colorless"), YOU))).expect("a creature");
    assert!(matches!(filtered.sac, Sac::One(ref t) if t.creature(true) && t.creature(false)));
    assert_eq!(filtered.mana, vec![Sym::Generic(1)]);
    // No sacrifice, two of them, or mana for another player: no outlet.
    assert!(mana_sac::outlet_ab(&v(&ability(r#""TapSymbol""#, &one(1, "Green"), YOU))).is_none());
    assert!(mana_sac::outlet_ab(&v(&ability(&format!("{SELF},{CREATURE}"), &one(1, "Green"), YOU))).is_none());
    assert!(mana_sac::outlet_ab(&v(&ability(SELF, &one(1, "Green"), r#"{"kind":"All"}"#))).is_none());
}

fn treasure(n: i64, tapped: bool, subtype: &str) -> Value {
    let ab = ability(&format!(r#""TapSymbol",{SELF}"#), &any_colour(), YOU);
    v(&format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":{tapped}}},"players":{YOU},"tokens":[{{"amount":{{"kind":"Constant","args":{n}}},"recipe":{{"Defined":{{"abilities":[{{"kind":"Activated","args":{ab}}}],"abilities_of":null,"card_types":["Artifact"],"colors":[],"power_toughness":null,"subtypes":["{subtype}"],"supertypes":[]}}}}}}]}}}}}}}}]}}"#
    ))
}

#[test]
fn a_treasure_recipe_gives_the_count() {
    assert_eq!(mana_sac::treasures(Some(&treasure(2, false, "Treasure"))).map(|(n, _)| n), Some(2));
    // Tapped, of another subtype, or too many: not read.
    assert!(mana_sac::treasures(Some(&treasure(1, true, "Treasure"))).is_none());
    assert!(mana_sac::treasures(Some(&treasure(1, false, "Gold"))).is_none());
    assert!(mana_sac::treasures(Some(&treasure(5, false, "Treasure"))).is_none());
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_mana_sac: no .cards/oracle-grammar; skipped");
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
    let (a, b) = (mana_sac::expand_mana_sac(corpus), mana_sac::expand_mana_sac(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for form in ["-self", "-card", "-token", "-make"] {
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
        assert_eq!(*v, Verdict::Pass, "{}\n{}", c.name, c.text);
    }
}

#[test]
fn the_wrong_engine_fails_only_a_creature_sacrificed_for_mana() {
    let Some(corpus) = corpus() else { return };
    let cases = mana_sac::expand_mana_sac(corpus).cases;
    let wrong = run_cases(&cases, &pin(), Mutation::ManaSacrificeDeathUnheard);
    let found: Vec<&str> = (cases.iter().zip(&wrong))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.as_str())
        .collect();
    // Exactly the outlet cases whose sacrifice is a creature, at the watcher's life fact: a
    // Treasure, or an outlet that is no creature sacrificing itself, has no death to hear.
    let died: Vec<&str> = (cases.iter())
        .filter(|c| c.text.contains("activate @s ability") && c.text.contains(" pass-to "))
        .map(|c| c.name.as_str())
        .collect();
    assert!(!died.is_empty(), "no case sacrifices a creature for mana");
    assert_eq!(found, died);
}
