//! A routine whose body holds every target register still compiles when its places are
//! read as one word, and the modal and count shapes that ran out of registers fit
//! (CR 601.2c, 608.2c, 608.2f, 700.2). Invented bodies only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{layout, routine};
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::modal::Modal;
use gx_ir::pay::{Pay, PayBy};
use gx_ir::value::Value;

fn place(i: u8) -> Target {
    Target {
        kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), i),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn batch(then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then,
        otherwise: Vec::new(),
    }
}

fn counter_on(i: u8, n: i32) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(ObjRef::Target(i)),
        counter: Counter::PlusOne,
        count: Value::Fixed(n),
    }
}

/// Whether the routine holds op `code` (`FOR_EACH_IN` is 0x0C).
fn has(c: &routine::Compiled, code: u8) -> bool {
    c.ops.iter().any(|o| o.opcode == code)
}

/// Eight places, one act on each of them: the batch of single targets is read as a word.
#[test]
fn eight_places_with_one_act_compile_as_one_word() {
    let b = Body {
        targets: (0..8).map(place).collect(),
        effects: vec![batch((0..8).map(|i| counter_on(i, 1)).collect())],
        ..Default::default()
    };
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    assert!(has(&c, 0x0C), "one loop over the word");
}

/// A place with another amount is another act: the batch is no word and keeps its refusal.
#[test]
fn acts_that_differ_are_not_a_word() {
    let mut then: Vec<Effect> = (0..8).map(|i| counter_on(i, 1)).collect();
    then[3] = counter_on(3, 2);
    let b = Body {
        targets: (0..8).map(place).collect(),
        effects: vec![batch(then)],
        ..Default::default()
    };
    let e = routine::compile(&b, &Subtypes::default()).err();
    assert_eq!(e.as_deref(), Some("compile:eight targets hold every register"));
}

/// The pay-or-be-countered mode of a three-target modal body fits beside the mode word.
#[test]
fn a_payment_mode_beside_three_targets_fits() {
    let spell = Target {
        kind: TargetKind::Object(Zone::Stack),
        filter: Filter::Spell,
        players: Players::All,
    };
    let creature = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let mana = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    let pay = Effect::PayBy(Box::new(PayBy {
        payer: PlayerRef::ControllerOf(ObjRef::Target(0)),
        pay: Pay {
            cost: Cost {
                parts: vec![CostPart::Mana(mana)],
            },
        },
        must: false,
    }));
    let b = Body {
        targets: vec![spell, creature.clone(), creature],
        effects: vec![Effect::Modal(Box::new(Modal {
            modes: vec![
                (
                    0,
                    vec![
                        pay,
                        Effect::If {
                            cond: Cond::Not(Box::new(Cond::Paid(0))),
                            then: vec![Effect::Counter(ObjSet::One(ObjRef::Target(0)), Destination::Graveyard)],
                            otherwise: Vec::new(),
                        },
                    ],
                ),
                (
                    1,
                    vec![Effect::Fight {
                        a: ObjRef::Target(1),
                        b: ObjRef::Target(2),
                    }],
                ),
            ],
        }))],
        ..Default::default()
    };
    routine::compile(&b, &Subtypes::default()).expect("compiles");
}

fn artifacts_of_defender() -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(CardType::Artifact),
                Filter::Controller(Relation::DefendingPlayerOfSource),
            ]),
        ]),
    }))
}

/// "Gets +1/+0 for each artifact the defending player controls" reads that count twice (the
/// toughness half is a product with zero): the second count reuses the first one's loop
/// registers.
#[test]
fn two_counts_of_the_defenders_artifacts_fit() {
    let pump = Continuous {
        duration: Duration::EndOfTurn,
        changes: vec![Change::PumpExpr {
            power: artifacts_of_defender(),
            toughness: Value::Expr(Box::new(Expr::Mul(Value::Fixed(0), artifacts_of_defender()))),
        }],
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
    };
    let body = Body {
        effects: vec![Effect::Continuous(pump)],
        ..Default::default()
    };
    let event = TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source));
    layout::trigger_row(&event, &body, &Subtypes::default()).expect("the trigger compiles");
}
