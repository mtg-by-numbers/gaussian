//! Moving non-search object sets onto the battlefield (`gx_front::lower::library`,
//! `gx_compile::routine::library`; CR 400.6, 614.1d, 110.2a).
//!
//! A put compiles to `PUT_ONTO_BATTLEFIELD` naming the controller it enters under
//! (CR 110.2a, `gx-core::exec::library`); that may be another player's card.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::library::{Chosen, Dest, FaceDown, Library, Turned};
use gx_prog::filter::prop;

fn target_your_gy_creature() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Owner(Relation::You),
        ]),
        players: Players::All,
    }
}

fn target_any_gy_creature() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn assert_ops(body: &Body, expect: &str) {
    let c = compile(body, &Subtypes::default()).expect("compiles");
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"), "{expect}");
}

/// CR 400.6, 110.2a: returning target creature card from your graveyard onto
/// the battlefield under your control compiles to `PUT_ONTO_BATTLEFIELD`.
#[test]
fn target_card_from_your_graveyard_compiles_to_put_onto_battlefield() {
    let body = Body {
        targets: vec![target_your_gy_creature()],
        effects: vec![Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(ObjSet::One(ObjRef::Target(0))),
            to: Dest::Battlefield,
            tapped: false,
            controller: PlayerRef::You,
        }))],
        ..Default::default()
    };
    assert_ops(&body, "PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0");
}

/// CR 400.6, 614.1d, 110.2a: returning target card onto the battlefield tapped
/// under its owner's control reads `OWNER` and passes it to `PUT_ONTO_BATTLEFIELD`.
#[test]
fn target_card_under_owners_control_reads_owner() {
    let body = Body {
        targets: vec![target_any_gy_creature()],
        effects: vec![Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(ObjSet::One(ObjRef::Target(0))),
            to: Dest::Battlefield,
            tapped: true,
            controller: PlayerRef::OwnerOf(ObjRef::Target(0)),
        }))],
        ..Default::default()
    };
    let owner = prop::OWNER;
    assert_ops(
        &body,
        &format!("GET r1, r0, #{owner}\nPUT_ONTO_BATTLEFIELD r0, r1, #1"),
    );
}

/// CR 400.6, 400.3: putting all creature cards from your graveyard onto the
/// battlefield under your control emits a batched `FOR_EACH_OBJ` loop.
#[test]
fn all_creature_cards_from_your_graveyard_compiles_to_batched_loop() {
    let set = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Type(CardType::Creature),
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(set),
            to: Dest::Battlefield,
            tapped: false,
            controller: PlayerRef::You,
        }))],
        ..Default::default()
    };
    assert_ops(
        &body,
        "BATCH_OPEN\nFOR_EACH_OBJ r0, #0, #4\nPUT_ONTO_BATTLEFIELD r0, ctx.controller, #0\nNEXT #1\nBATCH_CLOSE",
    );
}

/// CR 110.2a, 400.6: a card from any graveyard put onto the battlefield under
/// your control compiles to `PUT_ONTO_BATTLEFIELD` naming the controller; the
/// engine enters it under that seat (no `engine:put under another controller`).
#[test]
fn another_players_card_under_your_control_compiles() {
    let body = Body {
        targets: vec![target_any_gy_creature()],
        effects: vec![Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(ObjSet::One(ObjRef::Target(0))),
            to: Dest::Battlefield,
            tapped: false,
            controller: PlayerRef::You,
        }))],
        ..Default::default()
    };
    assert_ops(&body, "PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0");
}

/// End-to-end: hand-written `Move` to `Battlefield` lowers in `gx-front` and
/// compiles in `gx-compile`.
#[test]
fn move_target_to_battlefield_lowers_and_compiles() {
    let raw = r#"{"kind":"Move","args":{"objects":{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}},
        "destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":true},
        "controller":"Owner"}},"qualifiers":[]}}"#;
    let op = parse(raw.as_bytes()).expect("sample JSON parses");
    let eff = ability::effect(&op).expect("lowers");
    let body = Body {
        targets: vec![target_any_gy_creature()],
        effects: vec![eff],
        ..Default::default()
    };
    let owner = prop::OWNER;
    assert_ops(
        &body,
        &format!("GET r1, r0, #{owner}\nPUT_ONTO_BATTLEFIELD r0, r1, #1"),
    );
}

/// The move of the one target onto the battlefield under your control, with the arrival state `state`.
fn arrival(state: &str) -> String {
    format!(
        r#"{{"kind":"Move","args":{{"destination":{{"Battlefield":{{"arrival":{{"counters":[],"states":[{state}],"tapped":false}},"controller":{{"Player":{{"kind":"AbilityController"}}}}}}}},"objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}},"qualifiers":[]}}}}"#
    )
}

fn arriving(state: &str) -> Result<Vec<Effect>, String> {
    ability::effects_of(&parse(arrival(state).as_bytes()).expect("parses"))
}

/// CR 708.2, 708.3: a face-down put names what the effect says the card is; a list with no profile refuses.
#[test]
fn a_face_down_put_carries_its_profile() {
    let down = |ty: &str, n: u8| {
        format!(
            r#"{{"FaceDownAs":{{"artifact":true,"creature_type":{ty},"power":{{"kind":"Constant","args":{n}}},"toughness":{{"kind":"Constant","args":{n}}}}}}}"#
        )
    };
    let cyber = down(r#""Cyberman""#, 2);
    for (state, want, profile) in [
        (r#""FaceDown""#, FaceDown::Plain, 0),
        (cyber.as_str(), FaceDown::Cyberman, 4),
        (down("null", 5).as_str(), FaceDown::Artifact5, 5),
        (r#"{"FaceDownLand":"Forest"}"#, FaceDown::Forest, 6),
    ] {
        let effects = arriving(state).expect("lowers");
        let [Effect::Library(put)] = effects.as_slice() else {
            panic!("one put: {effects:?}");
        };
        assert!(
            matches!(&**put, Library::Put { to: Dest::BattlefieldTurned(Turned::FaceDown(d)), .. } if *d == want),
            "{put:?}"
        );
        let body = Body {
            targets: vec![target_any_gy_creature()],
            effects,
            ..Default::default()
        };
        let flags = 128 | profile << 8;
        assert_ops(
            &body,
            &format!("PUT_ONTO_BATTLEFIELD r0, ctx.controller, #{flags}"),
        );
    }
    for other in [
        down(r#""Cyberman""#, 3),
        down(r#""Zombie""#, 2),
        down("null", 4),
    ] {
        assert_eq!(arriving(&other), Err("shape:arrival".into()));
    }
}

/// CR 608.2d: "face up or face down" is its controller's yes or no, face down first.
#[test]
fn an_optional_state_is_a_choice_of_two_puts() {
    let state = r#"{"Optional":{"decider":{"kind":"AbilityController"},"entry":{"counters":[],"states":["FaceDown"],"tapped":false}}}"#;
    let body = format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"operation":{},"result":4294967295}}}}]}}"#,
        arrival(state)
    );
    let body = parse(body.as_bytes()).expect("parses");
    let effects = ability::body(Some(&body), vec![target_any_gy_creature()])
        .expect("lowers")
        .effects;
    let [Effect::MayElse(b)] = effects.as_slice() else {
        panic!("one choice: {effects:?}");
    };
    let to = |list: &[Effect]| match list {
        [Effect::Library(p)] => match &**p {
            Library::Put { to, .. } => Some(*to),
            _ => None,
        },
        _ => None,
    };
    let down = Dest::BattlefieldTurned(Turned::FaceDown(FaceDown::Plain));
    assert_eq!(
        (to(&b[0]), to(&b[1])),
        (Some(down), Some(Dest::Battlefield))
    );
}
