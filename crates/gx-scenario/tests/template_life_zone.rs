//! The `life-zone` template (docs/hld/16-scenarios.md, "Interaction templates"; #6485): the life
//! instructions it reads, the rules model its facts come from, and, with the card data, its cases
//! on the real engine and on its wrong engine.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_scenario::ledger;
use gx_scenario::run::engine::Mutation;
use gx_scenario::template::face::Corpus;
use gx_scenario::template::life_zone::{self, Life, Whom};
use gx_scenario::template::{Verdict, expand, run_cases};
use std::sync::OnceLock;

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("json")
}

fn ins(op: &str, n: i64, players: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"{op}","args":{{"amount":{{"kind":"Constant","args":{n}}},"players":{players}}}}}}}}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const OPPS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
const TARGET: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;

#[test]
fn a_body_of_one_or_two_fixed_life_instructions_is_read() {
    let drain = v(&format!(r#"{{"instructions":[{},{}]}}"#, ins("LoseLife", 2, OPPS), ins("GainLife", 2, YOU)));
    let want = vec![Life { whom: Whom::Opponents, delta: -2 }, Life { whom: Whom::You, delta: 2 }];
    assert_eq!(life_zone::life_body(Some(&drain)), Some(want));
    let each = v(&format!(r#"{{"instructions":[{}]}}"#, ins("LoseLife", 3, r#"{"kind":"All"}"#)));
    assert_eq!(life_zone::life_body(Some(&each)), Some(vec![Life { whom: Whom::Each, delta: -3 }]));
    // A target, a draw, or three instructions: not a body the template plays.
    let target = v(&format!(r#"{{"instructions":[{}]}}"#, ins("LoseLife", 2, TARGET)));
    assert!(life_zone::life_body(Some(&target)).is_none());
    let draw = v(&format!(r#"{{"instructions":[{}]}}"#, ins("Draw", 1, YOU)));
    assert!(life_zone::life_body(Some(&draw)).is_none());
    let three = v(&format!(r#"{{"instructions":[{0},{0},{0}]}}"#, ins("GainLife", 1, YOU)));
    assert!(life_zone::life_body(Some(&three)).is_none());
}

#[test]
fn the_model_checks_losses_between_resolutions_and_drops_a_leaver_s_ability() {
    let gain = [Life { whom: Whom::You, delta: 3 }];
    let drain = [Life { whom: Whom::Opponents, delta: -1 }];
    // Seat 1 at 1 life: the drain first takes it to 0, it loses before its gain resolves (704.5a,
    // 117.5), and its gain then does nothing (800.4a).
    let (life, lost) = life_zone::resolve([1, 20, 20, 20], &[(2, &drain), (1, &gain)]);
    assert_eq!((life, lost), ([0, 20, 19, 19], [true, false, false, false]));
    // The gain first: 4, then 3, still in.
    let (life, lost) = life_zone::resolve([1, 20, 20, 20], &[(1, &gain), (2, &drain)]);
    assert_eq!((life, lost), ([3, 20, 19, 19], [false; 4]));
    // "Each opponent" names only the seats still in the game.
    let both = [Life { whom: Whom::Each, delta: -2 }];
    let (life, lost) = life_zone::resolve([2, 20, 20, 20], &[(3, &both), (2, &drain)]);
    assert_eq!((life, lost), ([0, 18, 17, 17], [true, false, false, false]));
}

/// The release, read once per process; `None` (and the test returns) when it is not linked.
fn corpus() -> Option<&'static Corpus> {
    static C: OnceLock<Option<Corpus>> = OnceLock::new();
    let c = C.get_or_init(|| Corpus::open().expect("release opens"));
    if c.is_none() {
        eprintln!("template_life_zone: no .cards/oracle-grammar; skipped");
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
    let (a, b) = (life_zone::expand_life_zone(corpus), life_zone::expand_life_zone(corpus));
    assert_eq!((&a.cases, a.unsupported), (&b.cases, b.unsupported));
    assert!(!a.cases.is_empty() && a.cases.len() <= expand::CAP, "{} cases", a.cases.len());
    for form in ["-fire", "-exile", "-miss", "-borrowed", "-zero", "-first", "-last"] {
        assert!(a.cases.iter().any(|c| c.name.ends_with(form)), "no {form} case");
    }
    let mut names: Vec<&str> = a.cases.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), a.cases.len(), "a name is used twice");
    for c in &a.cases {
        assert!(c.text.lines().filter(|l| l.starts_with("def ")).all(|l| l.contains("\" oracle ")), "{}", c.text);
        assert!(c.text.contains("\nlost p") || !c.name.ends_with("-zero"), "{}", c.text);
    }
    let verdicts = run_cases(&a.cases, &pin(), Mutation::None);
    for (c, v) in a.cases.iter().zip(&verdicts) {
        assert_eq!(*v, Verdict::Pass, "{}\n{}", c.name, c.text);
    }
}

#[test]
fn the_wrong_engine_fails_only_a_seat_saved_or_spared_by_the_order_of_two_triggers() {
    let Some(corpus) = corpus() else { return };
    let cases = life_zone::expand_life_zone(corpus).cases;
    let wrong = run_cases(&cases, &pin(), Mutation::ZeroLifeWaitsForEmptyStack);
    let found: Vec<&str> = (cases.iter().zip(&wrong))
        .filter(|(_, v)| matches!(v, Verdict::Finding(_)))
        .map(|(c, _)| c.name.as_str())
        .collect();
    assert!(!found.is_empty(), "ZeroLifeWaitsForEmptyStack fails no case");
    // A seat at 0 with the other trigger still on the stack: only the two-trigger forms.
    assert!(found.iter().all(|n| n.ends_with("-first") || n.ends_with("-last")), "{found:?}");
}

