//! "Whenever a creature you control attacks alone" (#4584; CR 506.5, 603.2):
//! `Object { event: AttacksAlone }` lowers to `TriggerEvent::AttacksAlone` with
//! the object filter as written, for a creature of the controller's, the source
//! itself or the creature it is attached to. Inside an "A or B" trigger the
//! event is a class of its own (`anyof`), so it never joins a plain attack.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Alone, TriggerEvent};
use gx_front::ir::filter::{CardType, Filter, ObjRef};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// An enchantment whose one trigger waits for `event` and draws a card.
fn card(event: &str) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Enchantment"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}]}},"abilities":[{{"kind":"Triggered","args":{{"event":{event},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}}}}}}]}}"#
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

fn event(ev: &str) -> Result<TriggerEvent, String> {
    let c = lower::lower(&card(ev))?;
    match &c.abilities[..] {
        [Ability::Triggered { event, .. }] => Ok(event.clone()),
        other => panic!("one trigger expected, got {other:?}"),
    }
}

fn alone(objects: &str) -> String {
    format!(r#"{{"Object":{{"event":"AttacksAlone","objects":{objects}}}}}"#)
}

/// The source itself attacks alone.
#[test]
fn the_source_attacking_alone_lowers() {
    let got = event(&alone(r#"{"kind":"SameObject","args":{"kind":"Source"}}"#));
    assert_eq!(
        got,
        Ok(TriggerEvent::AttacksAlone(
            Filter::SameObject(ObjRef::Source),
            Alone::Combat
        ))
    );
}

/// Any creature passes its filter as it is written.
#[test]
fn a_creature_attacking_alone_lowers() {
    let got = event(&alone(r#"{"kind":"CardType","args":"Creature"}"#));
    assert_eq!(
        got,
        Ok(TriggerEvent::AttacksAlone(
            Filter::Type(CardType::Creature),
            Alone::Combat
        ))
    );
}

const SELF: &str = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;

/// "Attacks alone or blocks" is two abilities of one body, since no occurrence
/// is both (CR 603.2c).
#[test]
fn attacks_alone_or_blocks_splits_into_two_abilities() {
    let any = format!(
        r#"{{"AnyOf":[{},{{"Object":{{"event":"Blocks","objects":{SELF}}}}}]}}"#,
        alone(SELF)
    );
    let c = lower::lower(&card(&any)).expect("lowers");
    assert_eq!(c.abilities.len(), 2, "{:?}", c.abilities);
}

/// A plain attack is an attack alone's superset, so the pair is not provably
/// disjoint and stays refused (CR 603.2c).
#[test]
fn attacks_alone_or_attacks_stays_refused() {
    let plain = format!(r#"{{"Object":{{"event":"Attacks","objects":{SELF}}}}}"#);
    let any = format!(r#"{{"AnyOf":[{},{plain}]}}"#, alone(SELF));
    assert!(lower::lower(&card(&any)).is_err());
}

/// "This or a commander you control attacks alone" is two abilities of one
/// body: the source is one of your commanders at times, so the second event
/// excludes the source and one occurrence triggers once (CR 603.2c, 506.5).
#[test]
fn source_or_commander_attacking_alone_splits_without_overlap() {
    let cmd = r#"{"kind":"AllOf","args":[{"kind":"State","args":"Commander"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;
    let any = format!(r#"{{"AnyOf":[{},{}]}}"#, alone(cmd), alone(SELF));
    let c = lower::lower(&card(&any)).expect("lowers");
    let [
        Ability::Triggered {
            event: TriggerEvent::AttacksAlone(first, Alone::Combat),
            ..
        },
        Ability::Triggered {
            event: TriggerEvent::AttacksAlone(second, Alone::Combat),
            ..
        },
    ] = &c.abilities[..]
    else {
        panic!("two attack-alone triggers expected, got {:?}", c.abilities)
    };
    assert_eq!(*second, Filter::SameObject(ObjRef::Source));
    let Filter::AllOf(parts) = first else {
        panic!("{first:?}")
    };
    assert!(parts.contains(&Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)))));
}

/// "Attacks a player alone": alone against the player it attacks, whatever else attacks (CR 508.1b).
/// Any narrower set of players refuses.
#[test]
fn a_creature_attacking_a_player_alone() {
    let of = |defenders: &str| {
        event(&format!(
            r#"{{"Attack":{{"attackers":{{"kind":"CardType","args":"Creature"}},
                "by":null,"defenders":{{"PlayersAttackedAlone":{defenders}}}}}}}"#
        ))
    };
    assert_eq!(
        of(r#"{"kind":"All"}"#),
        Ok(TriggerEvent::AttacksAlone(
            Filter::Type(CardType::Creature),
            Alone::Player
        ))
    );
    assert!(of(r#"{"kind":"One","args":{"kind":"AbilityController"}}"#).is_err());
}
