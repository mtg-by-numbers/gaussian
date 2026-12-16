//! "Becomes the creature type of your choice" (CR 205.3m, 608.2d, 613.1d) as a
//! resolved effect: one layer-4 part that reads the choice's register. Hand-built
//! release JSON.

gx_alloc::install!();

use gx_compile::effects::X_REGS;
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::statics::Op;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const CHOOSE: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ChooseValue","args":{"choosers":{"kind":"One","args":{"kind":"AbilityController"}},"kind":"CreatureType","terms":{"count":{"Exactly":{"kind":"Constant","args":1}},"except":[],"options":[],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}"#;
const BECOME: &str = r#"{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"CreateContinuousEffect","args":{"affected":{"Objects":{"kind":"One","args":{"kind":"Source"}}},"changes":[{"kind":"ChosenType","args":{"kind":"CreatureType","mode":"Set"}}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}}}}}"#;

fn card(instructions: &[&str]) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"Blue"}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
        instructions.join(",")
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
        card: json::parse(body.as_bytes()).expect("valid json"),
    }
}

/// CR 205.3m, 608.2d: the effect after a creature-type choice sets the creature types
/// from the registers.
#[test]
fn the_effect_after_the_choice_reads_the_registers() {
    let c = lower::lower(&card(&[CHOOSE, BECOME])).expect("lowers");
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    let part = &row.effects.spell[0][0];
    assert_eq!(part.op, Op::SetCreatureTypes(0));
    assert!(part.from_regs);
    assert_eq!(X_REGS.0 + 1, X_REGS.1);
}

/// With no choice before it, the effect has no type to read: it refuses by name.
#[test]
fn the_effect_with_no_choice_before_it_is_refused() {
    let c = lower::lower(&card(&[BECOME])).expect("lowers");
    let e = layout::compile(&c, &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:chosen type before choice");
}
