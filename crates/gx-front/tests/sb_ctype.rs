//! "Choose a creature type" lowered by the `sb_ctype` lane (sb-run9; CR
//! 608.2d, 205.3m): the controller's choice of one creature type lowers to
//! `Effect::ChooseCreatureType`, and the instruction after it keeps reading the
//! choice as `Filter::ChosenType` (CR 607.2). Another chooser keeps the
//! `Operation::ChooseValue` refusal.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const EACH: &str = r#"{"kind":"Each","args":{"kind":"AllPlayers"}}"#;
const BOUND: &str = r#"{"kind":"One","args":{"kind":"Bound","args":0}}"#;
const DESTROY: &str = r#"{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"Destroy","args":{"objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Chosen","args":"CreatureType"}]}}},"regeneration":true}}}}"#;

/// The choice of one creature type by `chooser`.
fn choose(chooser: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue","args":{{"choosers":{chooser},"kind":"CreatureType","terms":{{"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"except":[],"options":[],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}"#
    )
}

/// A sorcery with no targets doing `instructions`.
fn card(instructions: &[String]) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"Black"}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
        instructions.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The spell's lowered effects, or the refusal.
fn effects(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let c = lower::lower(&card(instructions))?;
    match &c.abilities[..] {
        [Ability::Spell(b)] => Ok(b.effects.clone()),
        other => panic!("one spell ability expected, got {other:?}"),
    }
}

/// CR 608.2d, 607.2: the choice, then the destroy that reads it.
#[test]
fn the_controllers_creature_type_choice_lowers() {
    let es = effects(&[choose(YOU), DESTROY.to_owned()]).expect("lowers");
    assert!(
        matches!(&es[..], [Effect::ChooseCreatureType, Effect::Destroy(_)]),
        "the choice then the destroy: {es:?}"
    );
}

/// "Each player chooses" and a bound chooser keep the refusal.
#[test]
fn another_chooser_refuses() {
    for who in [EACH, BOUND] {
        let r = effects(&[choose(who), DESTROY.to_owned()]);
        assert!(r.is_err(), "refuses: {r:?}");
    }
}
