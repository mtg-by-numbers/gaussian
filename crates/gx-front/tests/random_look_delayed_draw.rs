//! Lowering for random hand look (CR 701.20e) and next-upkeep delayed
//! triggers (`DelayedStart::NextTurn` + `UpkeepBegins`, CR 603.7a, 603.7b).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::parse;
use gx_front::lower::index::Index;
use gx_front::lower::{self, judge};
use gx_front::ogram::{self, FaceRec, Release};
use gx_ir::ability::{Ability, DelayedTrigger, Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

const RANDOM_LOOK_DELAYED_DRAW: &str = "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24";

fn face(instructions: &str) -> FaceRec {
    let s = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"kind":"Any"}},"kind":"Player","players":{{"kind":"All"}},"slot":0}}]}},"body":{{"instructions":[{instructions}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000003617".into(),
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

fn spell_effects(instructions: &str) -> Result<Vec<Effect>, String> {
    let Ability::Spell(b) = lower::lower(&face(instructions))?.abilities.remove(0) else {
        panic!("expected spell");
    };
    Ok(b.effects)
}

fn rlook(chooser: &str, count: &str, zone: &str, action: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"WithSelections","args":{{"action":{action},"steps":[{{"binding":0,"chooser":"{chooser}","constraints":[],"count":{count},"objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}},"zone":"{zone}"}}}}}}}}}}]}}}}}}}}"#
    )
}

fn delayed_upkeep(start: &str, point: &str, players: &str, draw_who: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967293,"operation":{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{draw_who}}}}}}}}}]}} ,"event":{{"Turn":{{"players":{players},"point":"{point}"}}}},"expires":null,"intervening_if":null,"start":"{start}"}}}}}}}}"#
    )
}

#[test]
fn random_hand_look_and_next_upkeep_lower_and_refuse_near_misses() {
    let one = r#"{"Exactly":{"kind":"Constant","args":1}}"#;
    let amc = r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#;
    let two = r#"{"Exactly":{"kind":"Constant","args":2}}"#;
    let look0 = r#"{"kind":"LookAt","args":{"objects":{"kind":"Prepared","args":0},"player":{"kind":"AbilityController"}}}"#;
    let look1 = r#"{"kind":"LookAt","args":{"objects":{"kind":"Prepared","args":1},"player":{"kind":"AbilityController"}}}"#;
    let rev = r#"{"kind":"Reveal","args":{"objects":{"kind":"Prepared","args":0}}}"#;
    let want_look = vec![Effect::LookAtRandomInHand {
        player: PlayerRef::Target(0),
        n: 1,
    }];
    for cnt in [one, amc] {
        assert_eq!(
            spell_effects(&rlook("Chance", cnt, "Hand", look0)),
            Ok(want_look.clone())
        );
    }

    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let tgt = r#"{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;
    let all = r#"{"kind":"All"}"#;
    let want_dt = vec![Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: TriggerEvent::Step {
            step: Step::Upkeep,
            players: PlayerSet::All,
        },
        body: Body {
            effects: vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1))],
            ..Default::default()
        },
        subject: None,
        once: true,
        next: true,
        hold: None,
        player: None,
        number: None,
        first: false,
        waits: Some(gx_ir::ability::Waits::NextTurn),
        combat: false,
    }))];
    assert_eq!(
        spell_effects(&delayed_upkeep("NextTurn", "UpkeepBegins", all, you)),
        Ok(want_dt)
    );

    // CR 603.7c: the target player is kept by the trigger.
    let kept = spell_effects(&delayed_upkeep("NextTurn", "UpkeepBegins", all, tgt)).expect("lowers");
    let [Effect::DelayedTrigger(d)] = kept.as_slice() else {
        panic!("{kept:?}");
    };
    assert_eq!(d.player, Some(PlayerRef::Target(0)));
    let held = Effect::Draw(PlayerSet::One(PlayerRef::Held), Num::Fixed(1));
    assert_eq!(d.body.effects, vec![held]);

    for bad in [
        rlook("Controller", one, "Hand", look0),
        rlook("Chance", two, "Hand", look0),
        rlook("Chance", one, "Graveyard", look0),
        rlook("Chance", one, "Hand", look1),
        rlook("Chance", one, "Hand", rev),
        delayed_upkeep("NextTurn", "EndStepBegins", all, you),
        delayed_upkeep("NextTurn", "UpkeepBegins", you, you),
    ] {
        assert!(spell_effects(&bad).is_err(), "must refuse: {bad}");
    }
}

#[test]
fn real_random_look_delayed_draw_card_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("random_look_delayed_draw: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).unwrap();
    let got = ix
        .lower_one(RANDOM_LOOK_DELAYED_DRAW)
        .unwrap()
        .expect("card should lower");
    let Ability::Activated { body, .. } = &got.card.abilities[0] else {
        panic!("expected activated");
    };
    assert_eq!(body.effects.len(), 2);
    assert_eq!(
        body.effects[0],
        Effect::LookAtRandomInHand {
            player: PlayerRef::Target(0),
            n: 1
        }
    );
    let Effect::DelayedTrigger(d) = &body.effects[1] else {
        panic!("expected DelayedTrigger");
    };
    let upkeep = TriggerEvent::Step {
        step: Step::Upkeep,
        players: PlayerSet::All,
    };
    assert!(d.next && d.once && d.subject.is_none() && d.hold.is_none() && d.event == upkeep);
    let schema = Schema::new(&rel.schema).expect("schema");
    let bad = delayed_upkeep(
        "NextTurn",
        "EndStepBegins",
        r#"{"kind":"All"}"#,
        r#"{"kind":"One","args":{"kind":"AbilityController"}}"#,
    );
    let err = judge(&schema, &face(&bad)).expect_err("NextTurn EndStepBegins refuses");
    assert!(err.iter().any(|k| k == "shape:delayed return"), "{err:?}");
}
