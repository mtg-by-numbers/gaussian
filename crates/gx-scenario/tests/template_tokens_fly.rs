//! The `tokens-fly` template (docs/hld/16-scenarios.md, "Interaction templates"; #6485): what a
//! printed token recipe makes, which cards make tokens with flying, and, with the card data, its
//! cases on the real engine and on its wrong engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::{Ab, Corpus, Face, Sym};
use gx_scenario::template::tokens_fly::{self, Kind};
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

/// One CreateTokens instruction: `n` tokens of a recipe with keywords `kws`, for `players`.
fn body(n: i64, kws: &[&str], players: &str, tapped: bool) -> String {
    let abs: Vec<String> = kws.iter().map(|k| format!(r#"{{"kind":"Keyword","args":{{"kind":"{k}"}}}}"#)).collect();
    format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":{tapped}}},"players":{players},"tokens":[{{"amount":{{"kind":"Constant","args":{n}}},"recipe":{{"Defined":{{"abilities":[{}],"abilities_of":null,"card_types":["Artifact","Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["White","Blue"],"name":"FromSubtypes","power_toughness":[{{"kind":"Constant","args":1}},{{"kind":"Constant","args":2}}],"subtypes":["Thopter"],"supertypes":[]}}}}}}]}}}}}}}}]}}"#,
        abs.join(",")
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

#[test]
fn a_recipe_gives_the_count_and_the_token_s_face() {
    let (n, t) = tokens_fly::made(Some(&v(&body(2, &["Flying", "Haste"], YOU, false)))).expect("two thopters");
    assert_eq!((n, t.size, t.colours.clone()), (2, Some((1, 2)), vec!['U', 'W']));
    assert_eq!((t.types.len(), t.subtypes.clone(), t.keywords.len()), (2, vec!["Thopter".to_string()], 2));
    // No flying, a keyword that changes blocks, tapped, or for another player: not read.
    assert!(tokens_fly::made(Some(&v(&body(1, &["Vigilance"], YOU, false)))).is_none());
    assert!(tokens_fly::made(Some(&v(&body(1, &["Flying", "Menace"], YOU, false)))).is_none());
    assert!(tokens_fly::made(Some(&v(&body(1, &["Flying"], YOU, true)))).is_none());
    let each = r#"{"kind":"All"}"#;
    assert!(tokens_fly::made(Some(&v(&body(1, &["Flying"], each, false)))).is_none());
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

fn spell() -> Ab {
    let value = v(&format!(r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{}}}"#, body(1, &["Flying"], YOU, false)));
    Ab { kind: "Spell".into(), value }
}

fn activated(cost: &str) -> Ab {
    let value = v(&format!(
        r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{},"cost":{{"parts":[{cost}]}},"limits":{{"condition":null,"activators":null}}}}"#,
        body(1, &["Flying"], YOU, false)
    ));
    Ab { kind: "Activated".into(), value }
}

#[test]
fn a_maker_is_a_spell_an_activation_or_an_entering_trigger() {
    let m = tokens_fly::maker(&face(&["Sorcery"], vec![spell()], vec![Sym::Generic(1), Sym::Color('W')])).expect("a sorcery");
    assert_eq!((m.kind, m.mana.len(), m.count), (Kind::Spell, 2, 1));
    let tap = activated(r#"{"Mana":[{"Generic":2}]},"TapSymbol""#);
    let m = tokens_fly::maker(&face(&["Artifact"], vec![tap.clone()], vec![])).expect("an artifact");
    assert_eq!((m.kind, m.mana), (Kind::Activated, vec![Sym::Generic(2)]));
    let own = |from: &str, to: &str| Ab {
        kind: "Triggered".into(),
        value: v(&format!(
            r#"{{"announcement":{{"modes":null,"targets":[]}},"body":{},"event":{{"ZoneChange":{{"from":{from},"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},"to":"{to}"}}}},"intervening_if":null}}"#,
            body(1, &["Flying"], YOU, false)
        )),
    };
    let trig = own("null", "Battlefield");
    assert_eq!(tokens_fly::maker(&face(&["Creature"], vec![trig.clone()], vec![])).map(|m| m.kind), Some(Kind::Enters));
    let dies = own(r#""Battlefield""#, "Graveyard");
    assert_eq!(tokens_fly::maker(&face(&["Creature"], vec![dies.clone()], vec![])).map(|m| m.kind), Some(Kind::Dies));
    // An activated ability nobody activates is idle beside a trigger; a dying non-creature is not read.
    assert!(tokens_fly::maker(&face(&["Creature"], vec![dies.clone(), activated(r#"{"Discard":{}}"#)], vec![])).is_some());
    assert!(tokens_fly::maker(&face(&["Enchantment"], vec![dies], vec![])).is_none());
    // Two acting abilities, a cost it does not pay, or a planeswalker: no subject.
    assert!(tokens_fly::maker(&face(&["Creature"], vec![trig, tap.clone()], vec![])).is_none());
    assert!(tokens_fly::maker(&face(&["Artifact"], vec![activated(r#"{"Discard":{}}"#)], vec![])).is_none());
    assert!(tokens_fly::maker(&face(&["Planeswalker"], vec![tap], vec![])).is_none());
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_tokens_fly: no .cards/oracle-grammar; skipped");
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
    let (a, b) = (tokens_fly::expand_tokens_fly(corpus), tokens_fly::expand_tokens_fly(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for kind in ["cast @s", "activate @s", "op MOVE @s", "op DESTROY @s"] {
        assert!(a.cases.iter().any(|c| c.text.contains(kind)), "no case does {kind}");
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
fn the_wrong_engine_fails_the_blocks_of_a_token_flier() {
    let Some(corpus) = corpus() else { return };
    let cases = tokens_fly::expand_tokens_fly(corpus).cases;
    let wrong = run_cases(&cases, &pin(), Mutation::TokenFlyingUnreadInBlocks);
    let found: Vec<&str> = (cases.iter().zip(&wrong))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.as_str())
        .collect();
    assert!(found.len() == cases.len(), "{} of {} cases fail: {found:?}", found.len(), cases.len());
}

