//! "The colour of your choice" lowered by the `sb_colour` lane (sb-run6; CR
//! 608.2d, 105.1): the controller's choice of any one colour, then the
//! instructions that name it, lower to `Effect::ChooseAmong` of five lists in
//! W U B R G order, each naming its colour; an instruction after the last
//! that names the choice stays outside. Another chooser, or a choice nothing
//! names, keeps the `Operation::ChooseValue` refusal. A granted protection
//! from a colour lowers to `Change::GrantKeyword(Keyword::Protection)` (CR
//! 702.16a).

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::keyword::Keyword;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const THEIRS: &str = r#"{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Target","args":{"index":0,"slot":0}}}}"#;
const CHOSEN: &str = r#"{"kind":"Chosen","args":"Color"}"#;
const RED: &str = r#"{"kind":"Color","args":"Red"}"#;
const SCRY: &str = r#"{"kind":"Effect","args":{"result":4294967293,"operation":{"kind":"Scry","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}"#;

/// The choice of one colour by `chooser`.
fn choose(chooser: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue","args":{{"choosers":{chooser},"kind":"Color","terms":{{"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"except":[],"options":[{{"kind":"Term","args":{{"family":"ChoosableColor","form":"AnyColor","operands":[]}}}}],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}"#
    )
}

/// Target 0 gains protection from the colours `quality` names until end of turn.
fn protect(quality: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}}}},"changes":[{{"kind":"GrantKeyword","args":{{"kind":"Protection","args":{{"Objects":{{"filter":{quality},"kind":"Any"}}}}}}}}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}"#
    )
}

/// An instant targeting a creature you control, doing `instructions`.
fn card(instructions: &[String]) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"White"}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"args":"Creature","kind":"CardType"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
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

/// The colours mask a lowered protection grant on target 0 names.
fn protection_mask(e: &Effect) -> Option<u8> {
    match e {
        Effect::Continuous(x) if x.on == Recipient::Target(0) => match &x.changes[..] {
            [Change::GrantKeyword(Keyword::Protection(m))] => Some(*m),
            _ => None,
        },
        _ => None,
    }
}

/// CR 608.2d, 105.1: five lists, W U B R G, each granting protection from its
/// colour; the scry after the last naming stays outside the choice.
#[test]
fn the_colour_of_your_choice_is_five_lists() {
    let es = effects(&[choose(YOU), protect(CHOSEN), SCRY.to_owned()]).expect("lowers");
    let [Effect::ChooseAmong(lists), after] = &es[..] else {
        panic!("a choice then the scry: {es:?}");
    };
    assert!(
        !matches!(after, Effect::ChooseAmong(_)),
        "the scry is outside"
    );
    let masks: Vec<Option<u8>> = lists
        .iter()
        .map(|l| match &l[..] {
            [e] => protection_mask(e),
            _ => None,
        })
        .collect();
    assert_eq!(
        masks,
        vec![Some(1), Some(2), Some(4), Some(8), Some(16)],
        "one colour per list, in W U B R G order"
    );
}

/// CR 702.16a: a granted protection from a named colour is its mask.
#[test]
fn a_granted_protection_from_red_is_the_red_mask() {
    let es = effects(&[protect(RED)]).expect("lowers");
    assert_eq!(
        es.iter().map(protection_mask).collect::<Vec<_>>(),
        vec![Some(8)]
    );
}

/// Another player choosing keeps the refusal (the lane asks the controller).
#[test]
fn another_chooser_refuses() {
    let r = effects(&[choose(THEIRS), protect(CHOSEN)]);
    assert!(r.is_err(), "refuses: {r:?}");
}

/// A choice nothing names keeps the refusal.
#[test]
fn a_choice_nothing_names_refuses() {
    let r = effects(&[choose(YOU), SCRY.to_owned()]);
    assert!(r.is_err(), "refuses: {r:?}");
}
