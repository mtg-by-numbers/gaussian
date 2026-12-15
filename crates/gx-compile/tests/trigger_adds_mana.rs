//! "At the beginning of your precombat main phase, add {G}{G}": a triggered
//! ability that adds mana is an ordinary triggered ability, not a mana
//! ability: it triggers from a turn step, never from activating or resolving a
//! mana ability or from mana being added, so CR 605.1b's criteria do not hold
//! (CR 605.5). It compiles, and its routine carries the mana word its
//! `ADD_MANA` op reads: one `adds` entry, green (WUBRG index 4), amount 2.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::spell::On;

/// A 2/2 creature whose one ability is the trigger below.
const CARD: &str = r#"{
    "characteristics": {
        "card_types": ["Creature"],
        "supertypes": [],
        "subtypes": [],
        "mana_cost": [{"Generic": 2}],
        "power_toughness": [2, 2]
    },
    "abilities": [
        {"kind": "Triggered", "args": {
            "intervening_if": null,
            "limits": {"per_turn": null, "total": null},
            "event": {"Turn": {"point": "FirstMainPhaseBegins",
                "players": {"kind": "One", "args": {"kind": "AbilityController"}}}},
            "announcement": {"modes": null, "targets": []},
            "body": {"instructions": [
                {"kind": "Effect", "args": {"operation": {
                    "kind": "AddMana", "args": {
                        "players": {"kind": "One", "args": {"kind": "AbilityController"}},
                        "restriction": null,
                        "mana": {"Amount": {
                            "amount": {"kind": "Constant", "args": 2},
                            "color": "Green"
                        }}
                    }
                }}}
            ]}
        }}
    ]
}"#;

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000060501".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("valid json"),
    }
}

#[test]
fn a_step_trigger_that_adds_mana_compiles_as_an_ordinary_trigger() {
    let card = lower::lower(&face_rec(CARD)).expect("the trigger lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("the trigger compiles");
    assert_eq!(row.triggers.len(), 1, "one trigger row");
    let t = &row.triggers[0];
    assert_eq!(t.on, On::Step(3), "the precombat main phase");
    let want = assemble_text("ADD_MANA ctx.controller, k0\nRET").expect("assembles");
    assert_eq!(
        format!("{:?}", t.ops),
        format!("{want:?}"),
        "the routine adds mana as it resolves, on the stack (CR 605.5)"
    );
    assert_eq!(t.adds, vec![(4, 2)], "two green: WUBRG index 4");
    assert!(t.words.is_empty(), "no filter words in the routine");
}

/// "At the beginning of each of your main phases" (CR 505.1): the one printed
/// ability is two trigger rows, one on each main phase's step and no other
/// (not upkeep, draw, combat or the end step), with the same routine.
#[test]
fn each_main_phase_compiles_to_a_row_on_each_main_step() {
    let card_json = CARD.replace("FirstMainPhaseBegins", "MainPhaseBegins");
    let card = lower::lower(&face_rec(&card_json)).expect("the trigger lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("the trigger compiles");
    let ons: Vec<On> = row.triggers.iter().map(|t| t.on).collect();
    assert_eq!(ons, vec![On::Step(3), On::Step(9)], "precombat, postcombat");
    assert_eq!(
        format!("{:?}", row.triggers[0].ops),
        format!("{:?}", row.triggers[1].ops),
        "one body"
    );
}
