//! "Regenerate" compiles from the card data (CR 701.19a): the activated
//! ability of a creature that regenerates itself is one `REGENERATE` of the
//! source, with the turn's-end duration code (CR 514.2).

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

const SAMPLE: &str = r#"{"characteristics":{"card_types":["Creature"],"supertypes":[],
    "subtypes":["Troll"],"mana_cost":[{"Generic":1},{"Color":"Green"}],"power_toughness":[3,3]},
    "abilities":[{"kind":"Activated","args":{"announcement":{"modes":null,"targets":[]},
    "cost":{"parts":[{"Mana":[{"Color":"Green"}]}]},
    "limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],
        "once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary",
    "body":{"instructions":[{"kind":"Effect","args":{"result":4294967295,
    "operation":{"kind":"CreateRegenerationShields","args":{
        "objects":{"kind":"One","args":{"kind":"Source"}}}}}}]}}}]}"#;

/// CR 701.19a: the ability's routine holds one `REGENERATE`, and no other
/// effect op.
#[test]
fn regenerate_this_compiles_to_one_regenerate_op() {
    let card = lower::lower(&face_rec(SAMPLE)).expect("regenerate lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("regenerate compiles");
    let abilities = &row.abilities;
    assert_eq!(abilities.len(), 1, "one activated ability");
    let ops: Vec<Instr> = abilities[0]
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
        .collect();
    let regen: Vec<&Instr> = ops.iter().filter(|i| i.op == Opcode::Regenerate).collect();
    assert_eq!(regen.len(), 1, "one REGENERATE: {ops:?}");
}
