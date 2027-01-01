//! A delayed trigger at the next upkeep keeps the target player, or the controller of the spell the
//! creating one targets (CR 603.7c); any other reference to the target refuses.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, PlayerRef};

/// A spell with one spell target and a delayed trigger at the next upkeep whose
/// body draws up to two cards for `players`, inside a "may" of `decider` if given.
fn face(players: &str, decider: &str) -> FaceRec {
    let draw = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"DrawUpTo","args":{{"amount":{{"kind":"Constant","args":2}},"players":{players}}}}}}}}}"#
    );
    let body = if decider.is_empty() {
        draw
    } else {
        format!(r#"{{"kind":"Optional","args":{{"decider":{decider},"body":{{"instructions":[{draw}]}}}}}}"#)
    };
    let target = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},"distribute":null,"filter":{"kind":"Any"},"kind":{"Object":{"kind":"Spell","zones":["Stack"]}},"players":null,"slot":0}"#;
    let op = format!(
        r#"{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{body}]}},"event":{{"Turn":{{"players":{{"kind":"All"}},"point":"UpkeepBegins"}}}},"expires":null,"intervening_if":null,"start":"NextTurn"}}}}"#
    );
    let s = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{target}]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967293,"operation":{op}}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000004793".into(),
        name: "Stub Standin".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: parse(s.as_bytes()).expect("sample JSON parses"),
    }
}

const CONTROLLER_OF_TARGET: &str =
    r#"{"kind":"ControllerOf","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;

fn one(p: &str) -> String {
    format!(r#"{{"kind":"One","args":{p}}}"#)
}

/// The delayed trigger of the first effect of the first spell, if the card lowers.
fn delayed(f: &FaceRec) -> Result<Box<gx_ir::ability::DelayedTrigger>, String> {
    let card = lower::lower(f).map_err(|e| format!("{e:?}"))?;
    match card.abilities.into_iter().next() {
        Some(Ability::Spell(b)) => match b.effects.into_iter().next() {
            Some(Effect::DelayedTrigger(d)) => Ok(d),
            e => panic!("expected a delayed trigger, got {e:?}"),
        },
        a => panic!("expected spell, got {a:?}"),
    }
}

#[test]
fn the_controller_of_the_target_is_kept_and_read_as_held() {
    let f = face(&one(CONTROLLER_OF_TARGET), CONTROLLER_OF_TARGET);
    let d = delayed(&f).expect("lowers");
    assert_eq!(d.player, Some(PlayerRef::ControllerOf(ObjRef::Target(0))));
    assert!(d.once && d.next);
    let want = Effect::DrawUpTo { player: PlayerRef::Held, n: gx_ir::value::Value::Fixed(2) };
    assert_eq!(d.body.effects, vec![want]);
}

/// "That player": the target itself, whatever the announcement lets it be.
#[test]
fn the_target_player_is_kept_and_read_as_held() {
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let d = delayed(&face(&one(target), "")).expect("lowers");
    assert_eq!(d.player, Some(PlayerRef::Target(0)));
    let want = Effect::DrawUpTo { player: PlayerRef::Held, n: gx_ir::value::Value::Fixed(2) };
    assert_eq!(d.body.effects, vec![want]);
}

/// The owner of a target stays refused: with no target the player is still chosen (CR 608.2d).
#[test]
fn every_other_reference_to_the_creating_target_still_refuses() {
    let owner = r#"{"kind":"OwnerOf","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;
    let other = r#"{"kind":"ControllerOf","args":{"kind":"Target","args":{"index":1,"slot":1}}}"#;
    for (players, decider) in [(one(owner), ""), (one(CONTROLLER_OF_TARGET), other)] {
        assert!(delayed(&face(&players, decider)).is_err(), "{players} {decider}");
    }
}
