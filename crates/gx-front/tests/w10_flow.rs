//! The flow family's lowering (`gx_front::lower::flow`): an `If` instruction to
//! `Effect::If` (CR 608.2c), an `Optional` one to `Effect::May` (608.2d), a
//! triggered ability's intervening "if" to a leading `Effect::Intervening`
//! (603.4), and a trigger event's own condition to the same leading effect
//! wrapped in `Cond::OnEvent` (603.2). The flow family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, flow};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

const DRAW: &str = r#"{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{
    "amount":{"kind":"Constant","args":1},
    "players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":0}}"#;

const CONTROLS: &str = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":2}}}}}"#;

fn creatures_you_control() -> Num {
    Num::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }))
}

#[test]
fn flow_registers_its_kinds() {
    for k in [
        "Instruction::If",
        "Instruction::Optional",
        "Condition::Compare",
        "Condition::ObjectMatches",
        "Condition::Not",
        "Condition::AllOf",
        "Condition::AnyOf",
        "Condition::GiftPromised",
        "EventSpec::Filtered",
        "ObjectFilter::State",
        "ObjectState::Kicked",
        "ObjectFilter::KickedWith",
    ] {
        assert!(flow::KINDS.contains(&k), "{k}");
    }
}

/// CR 608.2c: "if you control two or more creatures, draw a card" with no
/// `otherwise`.
#[test]
fn an_if_lowers_its_condition_and_branches() {
    let i = json(&format!(
        r#"{{"kind":"If","args":{{"condition":{CONTROLS},
            "then":{{"instructions":[{DRAW}]}},"otherwise":{{"instructions":[]}}}}}}"#
    ));
    let Some(Ok(Effect::If {
        cond,
        then,
        otherwise,
    })) = flow::instruction(&i)
    else {
        panic!("an If lowers");
    };
    assert_eq!(
        cond,
        Cond::Compare(creatures_you_control(), Cmp::Ge, Num::Fixed(2))
    );
    assert_eq!(then.len(), 1);
    assert!(otherwise.is_empty());
}

/// CR 608.2d: "you may draw a card"; a decider other than the controller
/// refuses by its shape.
#[test]
fn an_optional_step_of_its_controller_lowers_to_may() {
    let may = |who: &str| {
        json(&format!(
            r#"{{"kind":"Optional","args":{{"body":{{"instructions":[{DRAW}]}},
                "decider":{{"kind":"{who}"}}}}}}"#
        ))
    };
    assert!(matches!(
        flow::instruction(&may("AbilityController")),
        Some(Ok(Effect::May(v))) if v.len() == 1
    ));
    assert_eq!(
        refusal(flow::instruction(&may("EachOpponent")).unwrap()),
        "shape:optional decider"
    );
}

/// Every condition kind outside the family's refuses by its kind; an object
/// test names the source or a target.
#[test]
fn conditions_lower_or_refuse_by_kind() {
    let c = json(
        r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},
            "filter":{"kind":"CardType","args":"Creature"}}}"#,
    );
    assert_eq!(
        flow::condition(&c),
        Ok(Cond::Is(ObjRef::Source, Filter::Type(CardType::Creature)))
    );
    let not = json(&format!(r#"{{"kind":"Not","args":{CONTROLS}}}"#));
    assert!(matches!(flow::condition(&not), Ok(Cond::Not(_))));
    let did = json(r#"{"kind":"PlayerDid","args":{}}"#);
    assert_eq!(refusal(flow::condition(&did)), "Condition::PlayerDid");
    let other = json(
        r#"{"kind":"ObjectMatches","args":{"object":{"kind":"EventSubject"},
            "filter":{"kind":"Any"}}}"#,
    );
    assert_eq!(refusal(flow::condition(&other)), "ObjectRef::EventSubject");
}

fn triggered(intervening: &str, event: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"intervening_if":{intervening},
            "limits":{{"per_turn":null,"total":null}},"event":{event},
            "announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{DRAW}]}}}}}}"#
    ))
}

const UPKEEP: &str = r#"{"Turn":{"point":"UpkeepBegins","players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#;

/// CR 603.4: an intervening "if" is the body's leading effect.
#[test]
fn an_intervening_if_leads_the_body() {
    let Ok(Ability::Triggered { body, .. }) = ability::ability(&triggered(CONTROLS, UPKEEP)) else {
        panic!("the trigger lowers");
    };
    assert!(matches!(
        body.effects.first(),
        Some(Effect::Intervening(Cond::Compare(..)))
    ));
    assert_eq!(body.effects.len(), 2);
}

/// CR 603.2: a trigger event's own condition is the same leading effect,
/// wrapped so it is tested only when the event occurs; with an intervening
/// "if" as well it refuses by its shape.
#[test]
fn a_filtered_event_leads_with_an_event_condition() {
    let ev = format!(r#"{{"Filtered":{{"condition":{CONTROLS},"event":{UPKEEP}}}}}"#);
    let Ok(Ability::Triggered { body, .. }) = ability::ability(&triggered("null", &ev)) else {
        panic!("the trigger lowers");
    };
    assert!(matches!(
        body.effects.first(),
        Some(Effect::Intervening(Cond::OnEvent(_)))
    ));
    assert_eq!(
        refusal(ability::ability(&triggered(CONTROLS, &ev))),
        "shape:filtered event with an intervening if"
    );
}

/// CR 603.10a, 603.4, 608.2h: a self-dies trigger that tests its own source
/// joins that test into the look-back event filter (`subj_if`), while a dies
/// trigger of another permanent that tests the source still refuses.
#[test]
fn a_source_test_on_a_look_back_trigger_refuses() {
    let src = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},
        "filter":{"kind":"CardType","args":"Creature"}}}"#;
    let self_dies = r#"{"ZoneChange":{"from":"Battlefield","to":"Graveyard",
        "objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;
    let other_dies = r#"{"ZoneChange":{"from":"Battlefield","to":"Graveyard",
        "objects":{"kind":"CardType","args":"Creature"}}}"#;
    assert!(ability::ability(&triggered(src, self_dies)).is_ok());
    assert_eq!(
        refusal(ability::ability(&triggered(src, other_dies))),
        "shape:source test on a look-back trigger"
    );
    assert!(ability::ability(&triggered(src, UPKEEP)).is_ok());
}

/// CR 603.10a: a to-graveyard trigger from any zone is a look-back too.
#[test]
fn a_source_test_on_a_to_graveyard_trigger_refuses() {
    let src = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},
        "filter":{"kind":"CardType","args":"Creature"}}}"#;
    let ev = r#"{"ZoneChange":{"from":null,"to":"Graveyard",
        "objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;
    assert_eq!(
        refusal(ability::ability(&triggered(src, ev))),
        "shape:source test on a look-back trigger"
    );
}

/// A body instruction of a kind that no lane lowers is refused by its name.
#[test]
fn other_instructions_keep_todays_refusal() {
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[{"kind":"Repeatable","args":{}}]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "Instruction::Repeatable");
}

/// CR 608.2c: "for each of them" needs a name for the object each pass is about: a loop without
/// one is refused.
#[test]
fn a_loop_over_objects_without_a_binding_refuses() {
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
            "body":{"instructions":[{"kind":"ForEachObject","args":{}}]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "shape:for each binding");
}

/// CR 607.2a, 607.3: "the exiled card" is the linked set, asked for as the one at index 0 of it
/// and read as each card of it. Another index would be one card of several: refused.
#[test]
fn the_exiled_card_is_the_linked_set_at_index_zero_only() {
    let moved = |index: u8| {
        json(&format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":
            {{"kind":"Move","args":{{"destination":{{"OwnersHand":{{}}}},"objects":{{"kind":"InZone",
            "args":{{"zone":"Exile","objects":{{"kind":"One","args":{{"kind":"Query","args":
            {{"index":{index},"objects":{{"kind":"Zone","args":{{"kind":"Card","scope":{{"Shared":"Exile"}},
            "filter":{{"kind":"ExiledWith","args":{{"kind":"Source"}}}}}}}}}}}}}}}}}}}}}}}}}}]}}}}}}"#
        ))
    };
    let lowered = format!("{:?}", ability::ability(&moved(0)).expect("the linked set"));
    assert!(lowered.contains("ExiledWith"), "{lowered}");
    assert_eq!(refusal(ability::ability(&moved(1))), "ObjectSet::InZone");
}
