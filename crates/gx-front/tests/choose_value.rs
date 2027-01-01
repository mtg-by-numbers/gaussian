//! "Choose a creature type" lowered by `lower::choose_value` (CR
//! 608.2d, 205.3m): the controller's choice of one creature type lowers to
//! `Effect::ChooseCreatureType(None)`, and the instruction after it keeps reading the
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
        matches!(&es[..], [Effect::ChooseCreatureType(None), Effect::Destroy(_)]),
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

/// The choice by `chooser` of one of `options`, with `flag` set.
fn number(chooser: &str, options: &[i32], flag: &str) -> String {
    let all: Vec<String> = options
        .iter()
        .map(|n| format!(r#"{{"kind":"Integer","args":{n}}}"#))
        .collect();
    let options = format!(r#""options":[{}]"#, all.join(","));
    choose(chooser)
        .replace("CreatureType", "Number")
        .replace(r#""options":[]"#, &options)
        .replace(&format!(r#""{flag}":false"#), &format!(r#""{flag}":true"#))
}

/// CR 107.1, 608.2d: the numbers of a printed range, each one between its ends.
#[test]
fn a_number_between_two_printed_ones_lowers() {
    use gx_front::ir::arith::{CHOSEN_NUMBER, Expr};
    use gx_front::ir::value::Value;
    for (lo, hi) in [(0u8, 10u8), (1, 10), (0, 13)] {
        let all: Vec<i32> = (i32::from(lo)..=i32::from(hi)).collect();
        let es = effects(&[number(YOU, &all, "")]).expect("lowers");
        let want = Value::Expr(Box::new(Expr::PickNumber(lo, hi)));
        assert_eq!(es, [Effect::BindValue(CHOSEN_NUMBER, want)]);
    }
}

/// "Any number" has no printed top, a gap is no range, and a secret, a random or another player's choice is
/// not the controller's open one (CR 107.1, 608.2d).
#[test]
fn another_choice_of_a_number_refuses() {
    for c in [
        number(YOU, &[], ""),
        number(YOU, &[3], ""),
        number(YOU, &[0, 1, 3], ""),
        number(YOU, &[2, 1], ""),
        number(YOU, &[-1, 0, 1], ""),
        number(YOU, &[0, 1, 2], "secret"),
        number(YOU, &[0, 1, 2], "random"),
        number(EACH, &[0, 1, 2], ""),
        number(BOUND, &[0, 1, 2], ""),
    ] {
        let r = effects(std::slice::from_ref(&c));
        assert!(r.is_err(), "{c}: {r:?}");
    }
}

/// CR 607.2d: a direction or a card name chosen at the end of a text is kept by the source, for its
/// other abilities to read; with an instruction after it a direction keeps the refusal.
#[test]
fn a_choice_that_ends_its_text_is_kept() {
    use gx_front::ir::effect::{KeptChoice, KeywordAct};
    let kept = |k| Effect::KeywordAct(Box::new(KeywordAct::KeepChosen(k)));
    let of = |kind: &str| choose(YOU).replace("CreatureType", kind);
    let words = [0, 1].map(|i| vec![kept(KeptChoice::Word(i))]).to_vec();
    assert_eq!(
        effects(&[of("Direction")]),
        Ok(vec![Effect::ChooseAmong(words)])
    );
    assert!(effects(&[of("Direction"), DESTROY.to_owned()]).is_err());
    let name = choose(YOU).replace("CreatureType", "CardName").replace(
        r#""options":[]"#,
        r#""options":[{"kind":"Term","args":{"family":"CardsInOracle","form":"AnyOracleCard","operands":[]}}]"#,
    );
    let got = effects(&[name]).expect("lowers");
    assert!(
        matches!(&got[..], [Effect::ChooseCardName(..), k] if *k == kept(KeptChoice::Name)),
        "{got:?}"
    );
}
