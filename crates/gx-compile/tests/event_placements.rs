//! The event's object tested in a trigger that is not a zone change, and
//! several counter placements in one instruction (Part of #2735, #4390):
//! the lowered release cards compile (CR 603.2, 608.2h, 608.2f), and two
//! placements on two objects are two `ADD_COUNTERS` in one batch.
//! The batch is invented IR; the cards are cited by Oracle id.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::{census::Schema, lower, ogram};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

const IDS: [&str; 10] = [
    "1b162dd3-3be6-406d-bf86-f7cc9eff098d",
    "f58117e4-ba85-41b8-8fd5-4245716a84dc",
    "5fff2bf4-9e26-4815-9bf6-672ed7e55b96",
    "c9db8f36-2c72-403e-b2b7-7cdfba5feaa4",
    "b95a6001-2773-43c1-a5ad-a37ef7c9f054",
    "916cf34a-fd2c-47fe-bebb-f7b52b3dabed",
    "802ff367-e52e-4f79-aa0f-96c45fe477a0",
    "00f1d167-c143-471d-bd52-da2a65d087c4",
    "682eb224-cab4-4829-810b-72e63a9ceb5d",
    "c8552706-83f2-41d7-8068-75891abb8bde",
];

#[test]
fn the_release_cards_lower_and_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("event_placements: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    let mut seen = [false; IDS.len()];
    rel.faces(|f, _| {
        let Some(pos) = IDS.iter().position(|id| *id == f.oracle_id) else {
            return;
        };
        if f.face_index != 0 || seen[pos] {
            return;
        }
        seen[pos] = true;
        let lowered = lower::judge(&schema, f).unwrap_or_else(|e| panic!("{}: {e:?}", f.oracle_id));
        compile(&lowered.card, &Subtypes::default())
            .unwrap_or_else(|e| panic!("{}: {e}", f.oracle_id));
    })
    .expect("faces decode");
    assert!(seen.iter().all(|&s| s), "seen: {seen:?}");
}

fn batch(then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then,
        otherwise: Vec::new(),
    }
}

fn add(on: ObjRef, count: Value) -> Effect {
    Effect::AddCounters {
        on: ObjSet::One(on),
        counter: Counter::PlusOne,
        count,
    }
}

/// The counts of `ADD_COUNTERS`, `EQ`, `BATCH_OPEN` and `BATCH_CLOSE` in an
/// attack trigger doing `effect`.
fn ops(effect: Effect) -> [usize; 4] {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: Body {
                effects: vec![effect],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let ops: Vec<Opcode> = row.triggers[0]
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("decodes").op)
        .collect();
    [
        Opcode::AddCounters,
        Opcode::Eq,
        Opcode::BatchOpen,
        Opcode::BatchClose,
    ]
    .map(|op| ops.iter().filter(|o| **o == op).count())
}

/// "Put a counter on this and counters equal to its power on that": two acts
/// in one batch, neither tested against the other's object (the amount reads
/// the power before the batch's events are applied, CR 608.2f). The same two
/// arms as one union ("a counter on each of this and that") test for one
/// object named twice, and so does a union inside an act.
#[test]
fn separate_acts_are_never_deduplicated_and_a_union_is() {
    let power = || Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)));
    let this = || add(ObjRef::Source, Value::Fixed(1));
    let that = || add(ObjRef::AttachedToSource, power());
    let acts = batch(vec![batch(vec![this()]), batch(vec![that()])]);
    assert_eq!(ops(acts), [2, 0, 1, 1]);
    assert_eq!(ops(batch(vec![this(), that()])), [2, 1, 1, 1]);
    let union_act = batch(vec![batch(vec![this()]), batch(vec![this(), that()])]);
    assert_eq!(ops(union_act), [3, 1, 1, 1]);
    // Two acts on the one object are two placements.
    let twice = batch(vec![batch(vec![this()]), batch(vec![this()])]);
    assert_eq!(ops(twice), [2, 0, 1, 1]);
}
