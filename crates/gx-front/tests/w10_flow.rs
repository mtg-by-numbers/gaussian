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
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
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

/// CR 603.10a, 603.4, 608.2h: the "if" of a trigger that looks back tests its source, whether the trigger
/// hears its own source, another permanent, or a card put into a graveyard from anywhere.
#[test]
fn a_source_test_on_a_look_back_trigger_lowers() {
    let src = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},
        "filter":{"kind":"CardType","args":"Creature"}}}"#;
    let own = r#"{"kind":"SameObject","args":{"kind":"Source"}}"#;
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    for (from, objects) in [
        ("\"Battlefield\"", own),
        ("\"Battlefield\"", creature),
        ("null", own),
    ] {
        let ev =
            format!(r#"{{"ZoneChange":{{"from":{from},"to":"Graveyard","objects":{objects}}}}}"#);
        assert!(ability::ability(&triggered(src, &ev)).is_ok(), "{ev}");
    }
    assert!(ability::ability(&triggered(src, UPKEEP)).is_ok());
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

const AGAIN: &str =
    r#"{"kind":"Effect","args":{"operation":{"kind":"RepeatProcess"},"result":4294967295}}"#;

/// A spell whose one instruction is the process `process`.
fn repeated(process: &str) -> Result<Vec<Effect>, String> {
    let a = json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{process}]}}}}}}"#
    ));
    match ability::ability(&a)? {
        Ability::Spell(b) => Ok(b.effects),
        other => panic!("a spell: {other:?}"),
    }
}

/// CR 608.2, 608.2d: a process that may be repeated is the body, and its last choice does the body
/// again; one that is repeated a number of times carries the number.
#[test]
fn a_repeated_process_is_the_body_done_again() {
    let may = format!(
        r#"{{"kind":"Optional","args":{{"decider":{{"kind":"AbilityController"}},"body":{{"instructions":[{AGAIN}]}}}}}}"#
    );
    let free = format!(r#"{{"kind":"Repeatable","args":{{"instructions":[{DRAW},{may}]}}}}"#);
    let draw = Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1));
    assert_eq!(repeated(&free), Ok(vec![draw.clone(), Effect::May(vec![Effect::Again(None)])]));
    let twice = format!(
        r#"{{"kind":"RepeatableWithLimit","args":{{"amount":{{"kind":"Constant","args":2}},"body":{{"instructions":[{DRAW},{AGAIN}]}}}}}}"#
    );
    assert_eq!(repeated(&twice), Ok(vec![draw, Effect::Again(Some(Num::Fixed(2)))]));
}

/// A process that is repeated for a payment, one beside other instructions, and one that moves its
/// target (a second pass would read it as the first did, CR 608.2b) are refused by name.
#[test]
fn a_process_repeated_for_a_payment_or_with_its_target_moved_refuses() {
    let paid = format!(
        r#"{{"kind":"Repeatable","args":{{"instructions":[{DRAW},{{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},"then":{{"instructions":[{AGAIN}]}},"otherwise":{{"instructions":[]}}}}}}]}}}}"#
    );
    assert_eq!(refusal(repeated(&paid)), "shape:process repeated for a payment");
    let moved = format!(
        r#"{{"kind":"Repeatable","args":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Destroy","args":{{"objects":{{"kind":"One","args":{{"kind":"Target","args":{{"slot":0,"index":0}}}}}}}}}},"result":0}}}},{AGAIN}]}}}}"#
    );
    assert_eq!(refusal(repeated(&moved)), "shape:process that moves its target");
    let beside = format!(r#"{DRAW},{{"kind":"Repeatable","args":{{"instructions":[{DRAW},{AGAIN}]}}}}"#);
    assert_eq!(refusal(repeated(&beside)), "Instruction::Repeatable");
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
