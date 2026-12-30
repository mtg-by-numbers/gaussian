//! Lowering of the controller looking at the top cards of a library or at a hand
//! (CR 701.20e, 401.2, 402.3): `Effect::LookAtTop` and `Effect::LookAtHand`.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::value::Value as Num;

fn face(instructions: &str) -> FaceRec {
    let s = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"kind":"Any"}},"kind":"Player","players":{{"kind":"All"}},"slot":0}}]}},"body":{{"instructions":[{instructions}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000005159".into(),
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

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const TGT: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;

fn zone(players: &str, zone: &str, filter: &str) -> String {
    format!(
        r#"{{"kind":"Zone","args":{{"filter":{filter},"kind":"Card","scope":{{"Players":{{"players":{players},"zone":"{zone}"}}}}}}}}"#
    )
}

fn look(looker: &str, objects: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"LookAt","args":{{"objects":{objects},"player":{{"kind":"{looker}"}}}}}}}}}}"#
    )
}

fn take(from: &str, n: i64, players: &str) -> String {
    format!(
        r#"{{"kind":"Take","args":{{"count":{{"kind":"Constant","args":{n}}},"from":"{from}","objects":{}}}}}"#,
        zone(players, "Library", r#"{"kind":"Any"}"#)
    )
}

#[test]
fn a_look_at_the_top_or_a_hand_lowers_and_a_near_miss_keeps_its_refusal() {
    let any = r#"{"kind":"Any"}"#;
    // The top card of your library, the top three of a target's: one effect each.
    assert_eq!(
        spell_effects(&look("AbilityController", &take("Top", 1, YOU))),
        Ok(vec![Effect::LookAtTop {
            by: PlayerRef::You,
            whose: PlayerRef::You,
            n: Num::Fixed(1)
        }])
    );
    assert_eq!(
        spell_effects(&look("AbilityController", &take("Top", 3, TGT))),
        Ok(vec![Effect::LookAtTop {
            by: PlayerRef::You,
            whose: PlayerRef::Target(0),
            n: Num::Fixed(3)
        }])
    );
    // A whole hand, of a target or of the controller.
    for (who, want) in [(TGT, PlayerRef::Target(0)), (YOU, PlayerRef::You)] {
        assert_eq!(
            spell_effects(&look("AbilityController", &zone(who, "Hand", any))),
            Ok(vec![Effect::LookAtHand(want)])
        );
    }
    // Near misses keep `Operation::LookAt`: another looker, the bottom, a graveyard, a filter.
    let creature = r#"{"kind":"HasType","args":"Creature"}"#;
    let misses = [
        look("Target", &take("Top", 1, YOU)),
        look("AbilityController", &take("Bottom", 1, YOU)),
        look("AbilityController", &zone(YOU, "Graveyard", any)),
        look("AbilityController", &zone(TGT, "Hand", creature)),
        look("AbilityController", &take("Top", 1, r#"{"kind":"All"}"#)),
    ];
    for m in misses {
        let err = spell_effects(&m).expect_err("a near miss stays refused");
        assert!(err.contains("Operation::LookAt"), "{m}: {err}");
    }
}
