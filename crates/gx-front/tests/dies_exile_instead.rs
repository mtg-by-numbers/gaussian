//! The destination replacement with a rider (`gx_front::lower::replace`): "if a
//! nontoken creature an opponent controls would die, instead exile that card
//! and create a 2/2 token" (CR 614.1a, 614.6, 111.1) lowers to
//! `Repl::DiesExileInstead`; a destination other than exile, a body without the
//! token and a source zone other than the battlefield keep the refusal. The
//! samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Repl};
use gx_front::ir::filter::{CardType, Filter, PlayerRef, Relation};
use gx_front::ir::shield::BodyAct;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const OBJECTS: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},
    {"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"},
    {"args":{"kind":"Token"},"kind":"Not"}],"kind":"AllOf"}"#;

const OWN_OBJECTS: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},
    {"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},
    {"args":{"kind":"Token"},"kind":"Not"}],"kind":"AllOf"}"#;

const DEST: &str = r#"{"args":{"operation":{"args":{"change":{"SetDestination":"__"}},
    "kind":"ModifyEvent"},"result":4294967295},"kind":"Effect"}"#;

const MAKE: &str = r#"{"args":{"operation":{"args":{"entry":{"controller":null,
    "counters":[],"states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},
    "kind":"One"},"tokens":[{"amount":{"args":1,"kind":"Constant"},"recipe":{"Defined":
    {"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,
    "chosen_creature_type":false,"colors":["Black"],"name":"FromSubtypes",
    "power_toughness":[{"args":2,"kind":"Constant"},{"args":2,"kind":"Constant"}],
    "subtypes":["Zombie"],"supertypes":[]}},"words":"CreatingEffect"}]},
    "kind":"CreateTokens"},"result":4294967294},"kind":"Effect"}"#;

fn replacement(from: &str, objects: &str, dest: &str, with_token: bool) -> Value {
    let mut body = vec![DEST.replace("__", dest)];
    if with_token {
        body.push(MAKE.to_owned());
    }
    json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"Battlefield","event":{{"ZoneChange":
        {{"from":"{from}","objects":{objects},"to":"Graveyard"}}}},
        "body":{{"instructions":[{}]}}}}}}"#,
        body.join(",")
    ))
}

/// Red on origin/main: the arm refuses `ReplacementEvent::ZoneChange`.
#[test]
fn dies_exile_instead_lowers() {
    let a = replacement("Battlefield", OBJECTS, "Exile", true);
    let Ok(Ability::Replacement(Repl::DiesExileInstead { objects, token })) = ability::ability(&a)
    else {
        panic!("not lowered: {:?}", ability::ability(&a));
    };
    assert_eq!(
        objects,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
            Filter::Not(Box::new(Filter::Token)),
        ])
    );
    assert_eq!(token.who, PlayerRef::You);
    assert_eq!(token.face.pt, Some((2, 2)));
    assert_eq!(token.face.subtypes, ["Zombie"]);
}

#[test]
fn other_shapes_keep_the_refusal() {
    for (name, a) in [
        ("hand", replacement("Battlefield", OBJECTS, "Hand", true)),
        ("from", replacement("Hand", OBJECTS, "Exile", true)),
    ] {
        assert!(ability::ability(&a).is_err(), "{name} must refuse");
    }
    // Without a token rider, a battlefield-to-graveyard exile lowers to the plain
    // `Repl::DiesInstead` shape (CR 614.1a, 700.4), not `DiesExileInstead`.
    assert!(matches!(
        ability::ability(&replacement("Battlefield", OBJECTS, "Exile", false)),
        Ok(Ability::Replacement(Repl::DiesInstead { .. }))
    ));
}

const ANY_OPP: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},
    {"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"}],
    "kind":"AllOf"}"#;

const MOVE: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":
    {"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"kind":"EventSubject"},
    "kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}"#;

/// The parser's shape of "exile it instead. When you do, create a token": a move of
/// the event's subject, then a reflexive trigger of one creation.
fn reflexive(objects: &str, condition: &str, moved: &str) -> Value {
    let reflex = format!(
        r#"{{"args":{{"operation":{{"args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{MAKE}]}},"condition":{condition},"performed":0}},
        "kind":"ReflexiveTrigger"}},"result":4294967294}},"kind":"Effect"}}"#
    );
    json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"Battlefield","event":{{"ZoneChange":
        {{"from":"Battlefield","objects":{objects},"to":"Graveyard"}}}},
        "body":{{"instructions":[{moved},{reflex}]}}}}}}"#
    ))
}

/// Red on origin/main: only the `SetDestination` body lowers, and the filter must say nontoken.
#[test]
fn reflexive_rider_over_any_opponent_creature_lowers() {
    let a = reflexive(ANY_OPP, "null", MOVE);
    let Ok(Ability::Replacement(Repl::DiesExileInsteadReflexive { objects, token })) =
        ability::ability(&a)
    else {
        panic!("not lowered: {:?}", ability::ability(&a));
    };
    assert_eq!(
        objects,
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ])
    );
    assert_eq!(token.face.subtypes, ["Zombie"]);
    let nontoken = reflexive(OBJECTS, "null", MOVE);
    assert!(matches!(
        ability::ability(&nontoken),
        Ok(Ability::Replacement(Repl::DiesExileInsteadReflexive { .. }))
    ));
}

#[test]
fn reflexive_rider_edges_refuse() {
    let hand = MOVE.replace(r#"{"Exile":{"arrival":
    {"counters":[],"states":[]},"visibility":"FaceUp"}}"#, r#"{"Hand":null}"#);
    let counted = MOVE.replace(r#""counters":[]"#, r#""counters":[1]"#);
    for (name, a) in [
        ("a condition", reflexive(ANY_OPP, r#"{"kind":"Always"}"#, MOVE)),
        ("a destination other than exile", reflexive(ANY_OPP, "null", &hand)),
        ("not the event subject", reflexive(ANY_OPP, "null", &MOVE.replace("EventSubject", "Source"))),
        ("an arrival", reflexive(ANY_OPP, "null", &counted)),
    ] {
        assert!(ability::ability(&a).is_err(), "{name} must refuse");
    }
}

/// Of any other permanents the token is made by a text behind the move (CR 614.6), either way it is said.
#[test]
fn a_token_for_other_creatures_is_a_text_behind_the_move() {
    for a in [
        replacement("Battlefield", OWN_OBJECTS, "Exile", true),
        reflexive(OWN_OBJECTS, "null", MOVE),
    ] {
        let Ok(Ability::Replacement(Repl::MovedThen { moved, then })) = ability::ability(&a) else {
            panic!("not lowered: {:?}", ability::ability(&a));
        };
        assert!(matches!(*moved, Repl::DiesInstead { .. }));
        assert!(matches!(&then[..], [s] if matches!(s.act, BodyAct::Run(_))));
    }
}
