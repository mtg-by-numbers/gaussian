//! "You may do it, but only once each turn" on a triggered ability (CR 603.2h,
//! 608.2d) through the census (`lower::judge`): a `PlayersDo` of the controller,
//! optional, limited, as the whole body lowers to [`Effect::MayOnceEachTurn`];
//! any other `PlayersDo` keeps its refusal by name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;

/// A trigger whose action puts a +1/+1 counter on each creature of the controller.
const COUNTERS: &str = r#"{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"any_one":false,"body":[{"args":{"instructions":[{"args":{"operation":{"args":{"placements":[{"amount":{"args":1,"kind":"Constant"},"kind":{"PowerToughness":[1,1]},"recipients":{"args":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}]},"kind":"Program"}],"once_each_turn":true,"optional":true,"otherwise":[],"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"PlayersDo"},"result":4294967294},"kind":"Effect"}]},"event":{"Player":{"event":"EntersUnderControl","objects":{"args":[{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"kind":"Token"}],"kind":"AllOf"},"players":{"kind":"All"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}"#;

/// The stand-in card's characteristics: a creature with no printed text.
const CHARS: &str = r#""characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"Green"}],"power_toughness":[2,2],"subtypes":["Dinosaur"],"supertypes":[]}"#;

fn card(trigger: &str) -> String {
    format!(r#"{{"abilities":[{trigger}],{CHARS}}}"#)
}

fn face_rec(card: &str) -> FaceRec {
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
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of `json`, `None` with no release.
fn judge(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("once_each_turn: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

/// `COUNTERS` with its one `from` text replaced by `to`.
fn edited(from: &str, to: &str) -> String {
    assert_eq!(COUNTERS.matches(from).count(), 1, "{from} is in the trigger once");
    COUNTERS.replace(from, to)
}

/// The events and bodies of the lowered triggered abilities.
fn bodies(l: &lower::Lowered) -> Vec<(&TriggerEvent, &[Effect])> {
    l.card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { event, body } => Some((event, body.effects.as_slice())),
            _ => None,
        })
        .collect()
}

/// The action is the whole body, on the event itself (no `OnceEachTurn` event).
#[test]
fn the_limited_action_is_the_whole_body() {
    let Some(r) = judge(&card(COUNTERS)) else { return };
    let l = r.expect("the card lowers");
    let all = bodies(&l);
    let [(event, effects)] = all[..] else {
        panic!("one triggered ability: {:?}", l.card.abilities);
    };
    assert!(!matches!(event, TriggerEvent::OnceEachTurn(_)), "{event:?}");
    let [Effect::MayOnceEachTurn(steps)] = effects else {
        panic!("one limited action: {effects:?}");
    };
    assert!(matches!(steps.as_slice(), [Effect::AddCounters { .. }]), "{steps:?}");
}

/// Every other `PlayersDo` keeps the refusal by name.
#[test]
fn other_shapes_keep_their_refusal() {
    let you = r#""players":{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let them = r#""players":{"args":{"kind":"ActivePlayer"},"kind":"One"}"#;
    let arm = r#""otherwise":[{"args":{"instructions":[]},"kind":"Program"}]"#;
    let cases = [
        // Not limited: "you may do it" any number of times.
        edited(r#""once_each_turn":true"#, r#""once_each_turn":false"#),
        // Not optional: the controller does it.
        edited(r#""optional":true"#, r#""optional":false"#),
        // Another player does it.
        edited(you, them),
        // An "otherwise" arm.
        edited(r#""otherwise":[]"#, arm),
    ];
    for c in cases {
        let Some(r) = judge(&card(&c)) else { return };
        let why = r.expect_err("the card refuses");
        assert!(why.iter().any(|w| w == "Operation::PlayersDo"), "{why:?}");
    }
}

/// A payment and its "if you do" are the steps of the action (CR 118.12).
#[test]
fn an_action_that_begins_with_a_payment_lowers() {
    let prog = r#"{"args":{"instructions":[{"args":{"operation":{"args":{"cost":{"parts":[{"Life":{"args":1,"kind":"Constant"}}]},"optional":false,"player":{"kind":"AbilityController"}},"kind":"PayCost"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":0,"kind":"PaymentChosen"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]},"kind":"Program"}"#;
    let (from, to) = (COUNTERS.find(r#""body":[{"#).expect("body") + 8, COUNTERS.find(r#"],"once_each_turn""#).expect("flag"));
    let trigger = format!("{}{}{}", &COUNTERS[..from], prog, &COUNTERS[to..]);
    let Some(r) = judge(&card(&trigger)) else { return };
    let l = r.expect("the card lowers");
    let all = bodies(&l);
    let [(_, [Effect::MayOnceEachTurn(steps)])] = all[..] else {
        panic!("one limited action: {all:?}");
    };
    assert!(matches!(steps.as_slice(), [Effect::PayMust(_), Effect::If { .. }]), "{steps:?}");
}

/// The parser wraps some "you may ... Do this only once each turn" triggers in
/// two identical `PlayersDo` nodes; peeling the duplicate wrapper lowers them,
/// while a different nested `PlayersDo` still refuses by name (CR 603.2h).
#[test]
fn a_duplicate_players_do_wrapper_lowers_and_a_different_one_refuses() {
    let pat = r#""body":{"instructions":["#;
    let body_start = COUNTERS.find(pat).expect("body") + pat.len();
    let body_end = COUNTERS.find(r#"]},"event""#).expect("event");
    let inner_inst = &COUNTERS[body_start..body_end];
    let wrapped_prog = format!(r#"{{"args":{{"instructions":[{inner_inst}]}},"kind":"Program"}}"#);
    let (from, to) = (
        COUNTERS.find(r#""body":[{"#).expect("body") + 8,
        COUNTERS.find(r#"],"once_each_turn""#).expect("flag"),
    );
    let dup = format!("{}{}{}", &COUNTERS[..from], wrapped_prog, &COUNTERS[to..]);
    let Some(r) = judge(&card(&dup)) else { return };
    let l = r.expect("a duplicate PlayersDo wrapper lowers");
    let all = bodies(&l);
    let [(_, [Effect::MayOnceEachTurn(steps)])] = all[..] else {
        panic!("one limited action: {all:?}");
    };
    assert!(matches!(steps.as_slice(), [Effect::AddCounters { .. }]), "{steps:?}");

    // A nested PlayersDo with different flags is another limit and stays refused.
    let diff = dup.replacen(r#""once_each_turn":true"#, r#""once_each_turn":false"#, 1);
    let Some(r) = judge(&card(&diff)) else { return };
    let why = r.expect_err("a non-identical nested PlayersDo refuses");
    assert!(why.iter().any(|w| w == "Operation::PlayersDo"), "{why:?}");
}
