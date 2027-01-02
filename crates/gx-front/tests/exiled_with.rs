//! "The cards exiled with this" (CR 607.1, 607.2a, 607.3), front half: the
//! set `Zone { Card, Shared(Exile), ExiledWith(Source) }` lowers to
//! `ObjSet::Zone { Exile, ExiledWith { link: 0 } }` (the face's first link id),
//! so a move of it out of exile lowers. `ExiledWith` as a test of one object,
//! another source, or another zone keeps its refusal. Invented bodies: no card
//! text.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};

const SET: &str = r#"{"kind":"Zone","args":{"kind":"Card","scope":{"Shared":"Exile"},"filter":{"kind":"ExiledWith","args":{"kind":"Source"}}}}"#;

/// A sorcery whose one effect is `Move` of `objects` to its owner's hand.
fn face(objects: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":1}}]}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Move","args":{{
        "destination":{{"OwnersHand":{{"counters":[],"states":[]}}}},"objects":{objects},"qualifiers":[]}}}},
        "result":4294967295}}}}]}}}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Warden".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// CR 607.2a: the cards exiled with this, put into the hand, read link 0.
#[test]
fn the_exiled_with_set_lowers_to_link_zero() {
    let card = lower::lower(&face(SET)).expect("the linked set lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell ability");
    };
    let want = ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::ExiledWith { link: 0 },
    };
    assert_eq!(
        body.effects,
        vec![Effect::Move(want, Destination::Hand)],
        "{:?}",
        body.effects
    );
}

/// Another source, another zone and another kind of object are not "exiled
/// with this": each keeps its refusal.
#[test]
fn other_exiled_with_shapes_still_refuse() {
    for bad in [
        SET.replace(
            r#""args":{"kind":"Source"}"#,
            r#""args":{"kind":"AbilityController"}"#,
        ),
        SET.replace(r#""Shared":"Exile""#, r#""Shared":"Graveyard""#),
        SET.replace(r#""kind":"Card","scope""#, r#""kind":"Permanent","scope""#),
    ] {
        assert!(lower::lower(&face(&bad)).is_err(), "{bad}");
    }
}

/// CR 607.2a: "the creature cards exiled with this" is the linked set with the other test beside it.
#[test]
fn the_exiled_with_set_may_be_narrowed() {
    let narrowed = SET.replace(
        r#""filter":{"kind":"ExiledWith","args":{"kind":"Source"}}"#,
        r#""filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ExiledWith","args":{"kind":"Source"}}]}"#,
    );
    let card = lower::lower(&face(&narrowed)).expect("the narrowed set lowers");
    let Ability::Spell(body) = &card.abilities[0] else {
        panic!("expected a spell ability");
    };
    let set = ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::ExiledWith { link: 0 },
        ]),
    };
    assert_eq!(body.effects, vec![Effect::Move(set, Destination::Hand)]);
}

/// CR 607.2a: "if there are cards exiled with this" asks the linked set. "If three or more cards have
/// been exiled with this" counts over the whole game, cards that left exile included, and is refused.
#[test]
fn a_count_of_all_ever_exiled_with_this_is_refused() {
    let test = |n: u8| {
        let text = format!(
            r#"{{"kind":"ObjectMatches","args":{{"object":{{"kind":"Source"}},"filter":{{"kind":"Property","args":{{"property":"ExiledCount","test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":{n}}}}}}}}}}}}}}}"#
        );
        lower::flow::condition(&parse(text.as_bytes()).expect("a condition"))
    };
    assert!(test(1).is_ok());
    assert!(test(3).is_err());
}
