//! Proliferate compiles from the card data (CR 701.34a): one `CHOOSE_OBJS`
//! (the permanents and players with a counter, chosen at once), and every
//! `ADD_COUNTERS` inside the routine's one `BATCH_OPEN` .. `BATCH_CLOSE`, so
//! every chosen permanent and player gets its counters at once.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::op::{Instr, Opcode};

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

fn face_rec(card_json: &str) -> FaceRec {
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
        card: json(card_json),
    }
}

/// A sorcery whose only instruction is a proliferate by its controller.
fn sample() -> String {
    String::from(
        r#"{"characteristics":{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],
            "mana_cost":[{"Generic":1}],"power_toughness":null},
            "abilities":[{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,
            "operation":{"kind":"Keyword","args":{
                "action":{"Proliferate":{"times":null}},
                "actor":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}}}]}"#,
    )
}

/// The compiled ops of the sample card.
fn ops() -> Vec<Opcode> {
    let card = lower::lower(&face_rec(&sample())).expect("proliferate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("proliferate compiles");
    row.ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok().map(|i| i.op))
        .collect()
}

/// CR 701.34a: one choice over the permanents and players, and the counters
/// are added in one batch.
#[test]
fn proliferate_compiles_one_choice_into_one_batch() {
    let ops = ops();
    assert_eq!(
        ops.iter().filter(|&&o| o == Opcode::ChooseObjs).count(),
        1,
        "one decision for the whole set: {ops:?}"
    );
    assert!(!ops.contains(&Opcode::ChooseMay), "no per-candidate ask");
    assert_eq!(
        ops.iter().filter(|&&o| o == Opcode::BatchOpen).count(),
        1,
        "one batch: {ops:?}"
    );
    assert_eq!(
        ops.iter().filter(|&&o| o == Opcode::BatchClose).count(),
        1,
        "one batch: {ops:?}"
    );
    // The batch's two loops: the chosen permanents, then the chosen seats.
    assert!(ops.contains(&Opcode::ForEachIn), "ops {ops:?}");
    assert_eq!(
        ops.iter().filter(|&&o| o == Opcode::ForEachSeat).count(),
        1,
        "one seat walk, in the batch: {ops:?}"
    );
    // Every add is inside the batch; the choice is outside it.
    let mut depth = 0i32;
    for op in &ops {
        match op {
            Opcode::BatchOpen => depth += 1,
            Opcode::BatchClose => depth -= 1,
            Opcode::AddCounters => assert_eq!(depth, 1, "ADD_COUNTERS outside the batch"),
            Opcode::ChooseObjs => assert_eq!(depth, 0, "CHOOSE_OBJS inside the batch"),
            _ => {}
        }
    }
    assert_eq!(depth, 0, "one closed batch");
    assert!(
        ops.contains(&Opcode::AddCounters),
        "the batch adds counters: {ops:?}"
    );
}

/// The counter kinds the routine checks are the ids the checks read.
#[test]
fn the_counter_kinds_are_the_engine_ids() {
    use gx_compile::routine::counter as c;
    assert_eq!(
        (
            c::PLUS_ONE,
            c::MINUS_ONE,
            c::LOYALTY,
            c::DEFENSE,
            c::STUN,
            c::PAGE
        ),
        (1, 2, 3, 4, 5, 6)
    );
    assert_eq!((c::SEAT_POISON, c::SEAT_RAD, c::SEAT_ENERGY), (1, 2, 3));
}

/// CR 701.34a, 715.2b: proliferate gives each kind of counter a chosen
/// permanent already has one more, lore/level/charge counters included, so a
/// Saga's next chapter can trigger, and a kind with no rules meaning of its own
/// too: one `ADD_COUNTERS` of counter id 0 (every kind held) for the permanents
/// and one for the seats.
#[test]
fn proliferate_adds_every_permanent_kind_lore_included() {
    let adds = ops().iter().filter(|&&o| o == Opcode::AddCounters).count();
    assert_eq!(adds, 2, "one every-kind add for permanents, one for seats");
}

/// CR 701.34a: "proliferate twice" compiles into two sequential batches.
#[test]
fn proliferate_twice_compiles_two_sequential_batches() {
    let twice = sample().replace(r#""times":null"#, r#""times":{"kind":"Constant","args":2}"#);
    let card = lower::lower(&face_rec(&twice)).expect("proliferate twice lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("proliferate twice compiles");
    let ops: Vec<Opcode> = row.ops.iter().filter_map(|&o| Instr::decode(o).ok().map(|i| i.op)).collect();
    assert_eq!(ops.iter().filter(|&&o| o == Opcode::ChooseObjs).count(), 2);
    assert_eq!(ops.iter().filter(|&&o| o == Opcode::BatchOpen).count(), 2);
}
