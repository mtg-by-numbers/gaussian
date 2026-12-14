//! Echo (CR 702.30a, 603.4): `Mechanic::Echo` with a mana cost lowers to an
//! upkeep trigger whose intervening "if" is `Cond::EchoDue`, an optional
//! payment and "sacrifice this" when it was not paid; the trigger row tests
//! `cond::ECHO`, the routine re-tests the source's controller on resolution,
//! and the face enters with `enter::flags::ECHO`. Every lowered card naming
//! echo compiles its echo trigger. Prints `echo: compiled <n> refused <m>`
//! and the whole-card refusals (another ability's).
//!
//! Cumulative upkeep (CR 702.24a), the other upkeep payment: every lowered
//! card whose cumulative upkeep lowers compiles that trigger alone, with the
//! age count read into a register both pay ops scale by; prints
//! `cumulative upkeep: lowered <n> refused <m>`.
//!
//! The hand-written samples are in the parser's shape: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, compile_card};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_prog::enter::flags;
use gx_prog::op::disassemble;
use gx_prog::spell::cond;
use std::collections::BTreeMap;

/// The echo scenario card by Oracle id (a 2/2 with echo {G}).
const ECHO_CARD: &str = "70a2b5ea-dae4-46e8-87eb-8c8d8dfb242b";

fn face_rec(cost: &str) -> FaceRec {
    let card = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Beast"],
                "mana_cost": [{{"Generic": 2}}, {{"Color": "Green"}}],
                "power_toughness": [3, 3]
            }},
            "abilities": [{{
                "kind": "WithPresentation",
                "args": {{
                    "label": null,
                    "reminder": true,
                    "ability": {{
                        "kind": "Mechanic",
                        "args": {{"mechanic": "Echo", "amount": null, "cost": {cost}, "filter": null}}
                    }}
                }}
            }}]
        }}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("valid json"),
    }
}

const MANA: &str = r#"{"parts":[{"Mana":[{"Generic":2},{"Color":"Green"}]}]}"#;

/// CR 702.30a: echo {2}{G} is "at the beginning of your upkeep, if this
/// came under your control since your last upkeep, sacrifice it unless you
/// pay {2}{G}".
#[test]
fn a_mana_echo_lowers_to_an_upkeep_trigger() {
    let card = lower::lower(&face_rec(MANA)).expect("echo lowers");
    let [Ability::Triggered { event, body }] = card.abilities.as_slice() else {
        panic!("one triggered ability: {:?}", card.abilities);
    };
    assert_eq!(
        *event,
        TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::One(PlayerRef::You),
        }
    );
    let [
        Effect::Intervening(Cond::EchoDue),
        Effect::Pay(_),
        Effect::If {
            cond,
            then,
            otherwise,
        },
    ] = body.effects.as_slice()
    else {
        panic!("intervening, pay, if: {:?}", body.effects);
    };
    assert_eq!(*cond, Cond::Not(Box::new(Cond::Paid(0))));
    assert!(otherwise.is_empty());
    assert_eq!(
        then.as_slice(),
        [Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::One(ObjRef::Source),
            one: false,
        }]
    );
}

/// A non-mana echo cost keeps refusing by name (CR 702.30a).
#[test]
fn a_non_mana_echo_refuses() {
    let discard = r#"{"parts":[{"Discard":{"count":{"kind":"Constant","args":1},"filter":null}}]}"#;
    let err = lower::lower(&face_rec(discard)).expect_err("a discard echo refuses");
    assert!(err.contains("Echo") || err.contains("CostPart"), "{err}");
}

/// The row tests `cond::ECHO` when the upkeep begins, the routine re-tests
/// the source's controller before it asks for the payment (CR 603.4), and
/// the face enters with `flags::ECHO`.
#[test]
fn an_echo_trigger_compiles_with_its_row_test_and_entry_flag() {
    let card = lower::lower(&face_rec(MANA)).expect("echo lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("echo compiles");
    let [t] = row.triggers.as_slice() else {
        panic!("one trigger row");
    };
    assert_eq!(t.cond.kind, cond::ECHO);
    assert_ne!(row.enter.entry().flags & flags::ECHO, 0);
    let mut text = String::new();
    disassemble(&t.ops, &mut text).expect("disassemble routine");
    let ctl = format!("ctx.self, #{}", gx_prog::filter::prop::CONTROLLER);
    let get = text.find(&ctl).expect("a GET of the source's controller");
    let pay = text.find("PAY").expect("a payment");
    assert!(get < pay, "the re-test comes first:\n{text}");
    let plain = Card {
        abilities: Vec::new(),
        ..card
    };
    let row = layout::compile(&plain, &Subtypes::default()).expect("a plain face compiles");
    assert_eq!(row.enter.entry().flags & flags::ECHO, 0);
}

/// Echo is only a trigger's leading intervening "if": its negation refuses.
#[test]
fn a_negated_echo_test_refuses() {
    let mut card = lower::lower(&face_rec(MANA)).expect("echo lowers");
    let Ability::Triggered { body, .. } = &mut card.abilities[0] else {
        panic!("triggered");
    };
    body.effects[0] = Effect::Intervening(Cond::Not(Box::new(Cond::EchoDue)));
    let err = layout::compile(&card, &Subtypes::default()).expect_err("Not(EchoDue) refuses");
    assert!(err.contains("intervening if"), "{err}");
}

/// Every lowered card naming echo carries an echo trigger that compiles
/// alone, and the scenario card compiles whole.
#[test]
fn real_echo_triggers_compile() {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut ok, mut no, mut seen) = (0, 0, 0);
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    for l in cards.iter().filter(|l| l.kinds.contains("Mechanic::Echo")) {
        seen += 1;
        let mut only = l.card.clone();
        only.abilities.retain(|a| {
            matches!(a, Ability::Triggered { body, .. }
                if matches!(body.effects.first(), Some(Effect::Intervening(Cond::EchoDue))))
        });
        assert_eq!(only.abilities.len(), 1, "{} has its echo", l.oracle_id);
        let row = compile_card(&[&only], l.layout, &st)
            .unwrap_or_else(|e| panic!("{} echo trigger compiles: {e}", l.oracle_id));
        assert_ne!(row[0].enter.entry().flags & flags::ECHO, 0);
        let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        match compile_card(&faces, l.layout, &st) {
            Ok(_) => ok += 1,
            Err(k) => {
                no += 1;
                *refusals.entry(k).or_default() += 1;
            }
        }
    }
    println!("echo: compiled {ok} refused {no}");
    for (k, n) in &refusals {
        println!("echo: refusal {k}\t{n}");
    }
    assert!(seen > 0, "a lowered card names echo");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == ECHO_CARD)
        .unwrap_or_else(|| panic!("{ECHO_CARD} lowers"));
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st).unwrap_or_else(|e| panic!("{ECHO_CARD} compiles: {e}"));
}

/// The cumulative upkeep scenario card by Oracle id (a 5/4 with cumulative
/// upkeep {G}).
const CUMULATIVE_CARD: &str = "2fd9a37f-151a-4501-9d8e-bc67cc902592";

/// Whether `a` is a lowered cumulative upkeep trigger (CR 702.24a).
fn cumulative(a: &Ability) -> bool {
    matches!(a, Ability::Triggered { body, .. }
        if body.effects.iter().any(|e| matches!(e, Effect::PayPerCounter(..))))
}

/// Every lowered card whose cumulative upkeep lowers compiles that trigger
/// alone: `COUNT_COUNTERS` of the source into the register both pay ops name
/// with the scale bit (CR 702.24a); the scenario card compiles whole.
#[test]
fn real_cumulative_upkeep_triggers_compile() {
    let Some(dir) = ogram::default_dir() else {
        panic!("{}", ogram::ABSENT);
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut lowered, mut refused) = (0, 0);
    let scale = gx_compile::routine::pay::PAY_SCALE;
    for l in cards
        .iter()
        .filter(|l| l.kinds.contains("Mechanic::CumulativeUpkeep"))
    {
        let mut only = l.card.clone();
        only.abilities.retain(cumulative);
        if only.abilities.is_empty() {
            refused += 1;
            continue;
        }
        lowered += 1;
        let row = compile_card(&[&only], l.layout, &st)
            .unwrap_or_else(|e| panic!("{} cumulative upkeep compiles: {e}", l.oracle_id));
        let mut text = String::new();
        disassemble(&row[0].triggers[0].ops, &mut text).expect("disassemble routine");
        assert!(text.contains("COUNT_COUNTERS"), "{text}");
        let scaled = text
            .lines()
            .filter(|l| l.contains("PAY_COST"))
            .filter_map(|l| {
                l.split(", #")
                    .nth(1)?
                    .split(',')
                    .next()?
                    .parse::<u16>()
                    .ok()
            })
            .filter(|ix| ix & scale != 0)
            .count();
        assert_eq!(scaled, 2, "both pay ops scale:\n{text}");
    }
    println!("cumulative upkeep: lowered {lowered} refused {refused}");
    assert!(lowered > 0, "a cumulative upkeep lowers");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == CUMULATIVE_CARD)
        .unwrap_or_else(|| panic!("{CUMULATIVE_CARD} lowers"));
    let faces: Vec<&Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    compile_card(&faces, l.layout, &st)
        .unwrap_or_else(|e| panic!("{CUMULATIVE_CARD} compiles: {e}"));
}
