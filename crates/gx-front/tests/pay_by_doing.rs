//! "You may [do something]; if you do, [effect]" where the thing done is an
//! action of the controller (`gx_front::lower::lanes::pay_by_doing`, CR 118.12,
//! 121.3, 608.2c, 608.2d): the release's optional `PayCost` of one `Draw` or
//! `PlayerAction` part and the `If` on it lower to one `Effect::May` over the
//! action and the `then` arm, the same ops the plain "you may" spelling gives.
//! Hand-built JSON of the release's shape, and two real faces; every other
//! shape keeps its refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};
use gx_ir::effect::Effect;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const NONE: u32 = u32::MAX;

const LOOTER: &str = "49136bdc-bc50-49a2-999a-1ef9c16ea130";
const NESTED: &str = "7cd8b017-8d59-4b55-bb9a-8d8e492ef1ac";
const DESTROYER: &str = "a77b5be2-f361-4135-ba25-670a74d268ac";
const BOTTOM_PICK: [&str; 3] = [
    "b5e51171-2e36-4b09-b43d-e5d437a19305",
    "10426070-2e6f-47a5-bc8d-16dcfb058b26",
    "c596b847-4e05-4279-8675-b4e39cb3dc91",
];
const WHOLE_HAND: [&str; 3] = [
    "c26964c7-4259-4281-b450-f0c2ed34b37c",
    "f2768bab-a6a4-490a-a676-fbfbfefdd8b8",
    "fb6d24cb-4e79-4d0c-b32f-47d5f709de1b",
];
const TARGET: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;

fn eff(op: &str, a: &str, result: u32) -> String {
    format!(r#"{{"kind":"Effect","args":{{"operation":{{"kind":"{op}","args":{a}}},"result":{result}}}}}"#)
}

fn constant(n: u32) -> String {
    format!(r#"{{"kind":"Constant","args":{n}}}"#)
}

fn one(p: &str) -> String {
    format!(r#"{{"kind":"One","args":{p}}}"#)
}

fn of_you(op: &str, n: u32) -> String {
    eff(op, &format!(r#"{{"amount":{},"players":{}}}"#, constant(n), one(YOU)), NONE)
}

fn discard(n: u32) -> String {
    eff(
        "Discard",
        &format!(r#"{{"amount":{},"players":{},"random":false}}"#, constant(n), one(YOU)),
        NONE,
    )
}

fn pay(parts: &str, optional: bool, player: &str) -> String {
    eff(
        "PayCost",
        &format!(r#"{{"cost":{{"parts":[{parts}]}},"optional":{optional},"player":{player}}}"#),
        0,
    )
}

fn if_paid(then: &[String], otherwise: &[String]) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},"otherwise":{{"instructions":[{}]}},"then":{{"instructions":[{}]}}}}}}"#,
        otherwise.join(","),
        then.join(",")
    )
}

fn draw_part(n: u32) -> String {
    format!(r#"{{"Draw":{{"count":{}}}}}"#, constant(n))
}

fn action_part(ins: &[String], player: &str) -> String {
    format!(r#"{{"PlayerAction":{{"body":{{"instructions":[{}]}},"player":{player}}}}}"#, ins.join(","))
}

fn lowered(ins: &[String]) -> Result<Vec<Effect>, String> {
    let b = json::parse(format!(r#"{{"instructions":[{}]}}"#, ins.join(",")).as_bytes()).expect("sample JSON");
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

fn may(ins: &[String]) -> Vec<Effect> {
    let inner = format!(r#"{{"kind":"Optional","args":{{"body":{{"instructions":[{}]}},"decider":{YOU}}}}}"#, ins.join(","));
    lowered(&[inner]).expect("the plain spelling lowers")
}

/// The one-draw spelling lowers to the ops of the plain "you may" around the
/// draw and the discard, and the effects of the `then` arm follow the action.
#[test]
fn a_draw_payment_is_one_may_over_the_draw_and_the_rest() {
    let got = lowered(&[pay(&draw_part(1), true, YOU), if_paid(&[discard(1)], &[])]).expect("lowers");
    assert_eq!(got, may(&[of_you("Draw", 1), discard(1)]));
    let [Effect::May(steps)] = got.as_slice() else {
        panic!("one May: {got:?}");
    };
    assert_eq!(steps.len(), 2, "the draw and the discard: {steps:?}");
}

/// A counted draw, and an action of the controller that always happens.
#[test]
fn a_counted_draw_and_a_life_gain_lower_the_same_way() {
    let got = lowered(&[pay(&draw_part(2), true, YOU), if_paid(&[discard(2)], &[])]).expect("lowers");
    assert_eq!(got, may(&[of_you("Draw", 2), discard(2)]));
    let act = pay(&action_part(&[of_you("GainLife", 3)], YOU), true, YOU);
    let got = lowered(&[act, if_paid(&[of_you("Draw", 1)], &[])]).expect("lowers");
    assert_eq!(got, may(&[of_you("GainLife", 3), of_you("Draw", 1)]));
}

/// Instructions before and after the pair stay where they are.
#[test]
fn the_instructions_around_the_pair_are_kept() {
    let ins = [of_you("GainLife", 1), pay(&draw_part(1), true, YOU), if_paid(&[discard(1)], &[]), of_you("GainLife", 2)];
    let got = lowered(&ins).expect("lowers");
    let mut want = lowered(&[of_you("GainLife", 1)]).unwrap();
    want.extend(may(&[of_you("Draw", 1), discard(1)]));
    want.extend(lowered(&[of_you("GainLife", 2)]).unwrap());
    assert_eq!(got, want);
}

fn destroy_target() -> String {
    eff("Destroy", &format!(r#"{{"objects":{},"regeneration":true}}"#, one(TARGET)), NONE)
}

/// Life equal to the target's toughness, as it last was (CR 608.2h).
fn gain_its_toughness() -> String {
    let t = format!(
        r#"{{"kind":"ObjectProperty","args":{{"information":"CurrentOrLastKnown","object":{TARGET},"property":"Toughness"}}}}"#
    );
    eff("GainLife", &format!(r#"{{"amount":{t},"players":{}}}"#, one(YOU)), NONE)
}

fn hand() -> String {
    format!(
        r#"{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{},"zone":"Hand"}}}}}}}}"#,
        one(YOU)
    )
}

fn discard_hand(result: u32) -> String {
    let n = format!(r#"{{"kind":"CountObjects","args":{}}}"#, hand());
    eff("Discard", &format!(r#"{{"amount":{n},"players":{},"random":false}}"#, one(YOU)), result)
}

fn draw_that_many(result: u32) -> String {
    let n = format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Transition","args":{{"phase":"Before","result":{result}}}}}}}"#
    );
    eff("Draw", &format!(r#"{{"amount":{n},"players":{}}}"#, one(YOU)), NONE)
}

fn pick_from_hand(result: u32) -> String {
    let count = r#"{"AsManyAsCan":{"kind":"Constant","args":1}}"#;
    eff(
        "ChooseObjects",
        &format!(r#"{{"constraints":[],"count":{count},"objects":{},"player":{YOU}}}"#, hand()),
        result,
    )
}

fn put_picked_on_bottom(result: u32) -> String {
    let dest = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Bottom"}}"#;
    eff(
        "Move",
        &format!(
            r#"{{"destination":{dest},"objects":{{"kind":"Selected","args":{result}}},"qualifiers":[]}}"#
        ),
        NONE - 1,
    )
}

/// An action on a target, the whole hand, or one card picked from the hand is
/// one `May` over the action and the rest, as the plain spelling lowers (CR
/// 608.2c, 608.2d); the target is read by the rest as it last was.
#[test]
fn an_action_on_a_target_or_the_hand_is_one_may() {
    let then = [gain_its_toughness()];
    let part = action_part(&[destroy_target()], YOU);
    let got = lowered(&[pay(&part, true, YOU), if_paid(&then, &[])]).expect("lowers");
    assert_eq!(got, may(&[destroy_target(), gain_its_toughness()]));
    // the whole hand, then a draw of as many as were discarded
    let part = action_part(&[discard_hand(0)], YOU);
    let got = lowered(&[pay(&part, true, YOU), if_paid(&[draw_that_many(0)], &[])]).expect("lowers");
    let [Effect::May(steps)] = got.as_slice() else { panic!("one May: {got:?}") };
    assert_eq!(steps.len(), 2, "the discard and the draw: {steps:?}");
    // the draw counts the cards the discard moved, under the May's own index
    assert!(format!("{:?}", steps[1]).contains("Moved(0)"), "{steps:?}");
    // one card of the hand on the library's bottom, then a draw
    let part = action_part(&[pick_from_hand(0), put_picked_on_bottom(0)], YOU);
    let got = lowered(&[pay(&part, true, YOU), if_paid(&[of_you("Draw", 1)], &[])]).expect("lowers");
    assert_eq!(got, may(&[pick_from_hand(0), put_picked_on_bottom(0), of_you("Draw", 1)]));
}

/// A pick or a move of something the lane does not name stays refused.
#[test]
fn a_move_or_a_pick_of_other_objects_stays_refused() {
    let then = [of_you("Draw", 1)];
    let all = r#"{"kind":"Selected","args":3}"#;
    let wrong = put_picked_on_bottom(0).replace(r#"{"kind":"Selected","args":0}"#, all);
    let part = action_part(&[pick_from_hand(0), wrong], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("CostPart::PlayerAction"));
    // a pick with nothing moved
    let part = action_part(&[pick_from_hand(0)], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("CostPart::PlayerAction"));
    // a destroy of no target
    let sac = destroy_target().replace(&one(TARGET), &one(YOU));
    let part = action_part(&[sac], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("CostPart::PlayerAction"));
}

fn search(owner: &str, result: u32) -> String {
    let choice = r#"{"constraints":[],"count":{"UpTo":{"kind":"Constant","args":1}},"filter":{"kind":"CardType","args":"Land"}}"#;
    eff(
        "Search",
        &format!(
            r#"{{"also":[],"choices":[{choice}],"either":false,"library_owner":{owner},"outside":false,"searcher":{YOU},"top":null}}"#
        ),
        result,
    )
}

fn found_to_hand(result: u32) -> String {
    let dest = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
    let objects = format!(r#"{{"kind":"Selected","args":{result}}}"#);
    eff("Move", &format!(r#"{{"destination":{dest},"objects":{objects},"qualifiers":[]}}"#), 1)
}

fn shuffle_you() -> String {
    eff("Shuffle", &format!(r#"{{"excluding":null,"players":{}}}"#, one(YOU)), NONE - 2)
}

/// "You may search your library ...; if you do, [effect]" (CR 118.12b): the
/// search is the optional action, so the rest follows only the choice to
/// search and sits inside the one question, as the plain "you may" spelling
/// of the search and the rest lowers.
#[test]
fn a_search_payment_is_one_may_over_the_search_and_the_rest() {
    let body = [search(YOU, 0), found_to_hand(0), shuffle_you()];
    let part = action_part(&body, YOU);
    let got = lowered(&[pay(&part, true, YOU), if_paid(&[of_you("GainLife", 2)], &[])]).expect("lowers");
    let [Effect::May(steps)] = got.as_slice() else { panic!("one May: {got:?}") };
    assert_eq!(steps.len(), 4, "the search, the put, the shuffle and the gain: {steps:?}");
    let mut plain = body.to_vec();
    plain.push(of_you("GainLife", 2));
    assert_eq!(got, may(&plain));
    // a payment that is not optional, and a search of another player's library
    let part = action_part(&body, YOU);
    assert!(refused(&[pay(&part, false, YOU), if_paid(&[of_you("GainLife", 2)], &[])]).contains("CostPart::PlayerAction"));
    let theirs = [search(r#"{"kind":"One","args":{"kind":"Opponent"}}"#, 0), found_to_hand(0), shuffle_you()];
    let part = action_part(&theirs, YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&[of_you("GainLife", 2)], &[])]).contains("CostPart::PlayerAction"));
    // a put of cards the search did not find
    let other = found_to_hand(0).replace(r#""args":0}"#, r#""args":3}"#);
    let part = action_part(&[search(YOU, 0), other, shuffle_you()], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&[of_you("GainLife", 2)], &[])]).contains("CostPart::PlayerAction"));
}

fn refused(ins: &[String]) -> String {
    lowered(ins).err().unwrap_or_else(|| panic!("lowers, but should not"))
}

/// Each shape the lane does not take keeps the shared lowering's refusal.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let then = [discard(1)];
    // not optional, another payer, a second cost part, an else arm
    assert!(refused(&[pay(&draw_part(1), false, YOU), if_paid(&then, &[])]).contains("CostPart::Draw"));
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let r = refused(&[pay(&draw_part(1), true, target), if_paid(&then, &[])]);
    assert!(r.contains("CostPart::Draw") || r.starts_with("shape:"), "{r}");
    let two = format!("{},{}", draw_part(1), draw_part(1));
    assert!(refused(&[pay(&two, true, YOU), if_paid(&then, &[])]).contains("CostPart::Draw"));
    assert!(refused(&[pay(&draw_part(1), true, YOU), if_paid(&then, &[of_you("GainLife", 1)])]).contains("CostPart::Draw"));
    // a second payment in the list
    let again = [pay(&draw_part(1), true, YOU), if_paid(&then, &[]), pay(&draw_part(1), true, YOU)];
    assert!(refused(&again).contains("CostPart::Draw"));
    // an action on a target, or one the lane does not list
    let on_target = eff(
        "GainLife",
        &format!(r#"{{"amount":{},"players":{}}}"#, constant(1), one(target)),
        NONE,
    );
    let part = action_part(&[on_target], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("CostPart::PlayerAction"));
    let reveal = eff("Reveal", &format!(r#"{{"objects":{}}}"#, one(YOU)), NONE);
    let part = action_part(&[reveal], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("CostPart::PlayerAction"));
    // the action of another player
    let part = action_part(&[of_you("GainLife", 1)], target);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("CostPart::PlayerAction"));
}

fn faces(ids: &[&str]) -> Option<Vec<FaceRec>> {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_by_doing: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut out = Vec::new();
    rel.faces(|f, _| {
        if ids.contains(&f.oracle_id.as_str()) {
            out.push(f.clone());
        }
    })
    .expect("faces");
    Some(out)
}

fn judged(f: &FaceRec) -> Result<lower::Lowered, Vec<String>> {
    let dir = ogram::default_dir().expect("release");
    let rel = ogram::Release::open(&dir).expect("release");
    lower::judge(&Schema::new(&rel.schema).expect("schema"), f)
}

/// The real faces of the destroy, the whole-hand discard and the bottom pick lower.
#[test]
fn real_faces_of_a_target_the_hand_and_a_pick_lower() {
    let ids: Vec<&str> = [&[DESTROYER][..], &BOTTOM_PICK, &WHOLE_HAND].concat();
    let Some(fs) = faces(&ids) else { return };
    for id in ids {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            judged(f).unwrap_or_else(|e| panic!("{id} refused: {e:?}"));
        }
        assert!(seen > 0, "the release has {id}");
    }
}

/// The real draw-then-discard trigger (refused as `CostPart::Draw` before)
/// lowers, and so does the real card with another `If` in its `then` arm.
#[test]
fn real_faces_lower() {
    let Some(fs) = faces(&[LOOTER, NESTED]) else { return };
    for id in [LOOTER, NESTED] {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            judged(f).unwrap_or_else(|e| panic!("{id} refused: {e:?}"));
        }
        assert!(seen > 0, "the release has {id}");
    }
}
