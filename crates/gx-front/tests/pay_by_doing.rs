//! "You may [do something]; if you do, [effect]" where the thing done is an
//! action of the controller (`gx_front::lower::lanes::pay_by_doing`, CR 118.12,
//! 121.3, 608.2c, 608.2d): the release's optional `PayCost` of one `Draw` or
//! `PlayerAction` part and the `If` on it lower to one `Effect::May` over the
//! action and the `then` arm, the same ops the plain "you may" spelling gives.
//! Hand-built JSON of the release's shape, and two real faces; every other
//! shape keeps its refusal.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_by_doing: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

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

/// A pick or a move of something no step can name is refused by that name.
#[test]
fn a_move_or_a_pick_of_other_objects_stays_refused() {
    let then = [of_you("Draw", 1)];
    let all = r#"{"kind":"Selected","args":3}"#;
    let wrong = put_picked_on_bottom(0).replace(r#"{"kind":"Selected","args":0}"#, all);
    let part = action_part(&[pick_from_hand(0), wrong], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("Operation::ChooseObjects"));
    // a pick with nothing moved
    let part = action_part(&[pick_from_hand(0)], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("Operation::ChooseObjects"));
    // a destroy of no target
    let sac = destroy_target().replace(&one(TARGET), &one(YOU));
    let part = action_part(&[sac], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("ObjectRef::AbilityController"));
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
    // one that nobody is asked about, and a search of another player's library
    let part = action_part(&body, YOU);
    assert_eq!(lowered(&[pay(&part, false, YOU), if_paid(&[of_you("GainLife", 2)], &[])]), Ok(act(&Asked::Nobody, &[&body[..], &[of_you("GainLife", 2)]].concat(), &[])));
    let theirs = [search(r#"{"kind":"One","args":{"kind":"Opponent"}}"#, 0), found_to_hand(0), shuffle_you()];
    let part = action_part(&theirs, YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&[of_you("GainLife", 2)], &[])]).contains("PlayerRef::One"));
    // a put of cards the search did not find
    let other = found_to_hand(0).replace(r#""args":0}"#, r#""args":3}"#);
    let part = action_part(&[search(YOU, 0), other, shuffle_you()], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&[of_you("GainLife", 2)], &[])]).contains("shape:selected"));
}

/// Who is asked about an act.
enum Asked {
    Nobody,
    You,
    Them(PlayerRef),
}

/// What an act that no cost part is read for lowers to: the steps `yes` when the first of them can be done, on
/// the word of whoever is asked, and else `no` (`lower::pay::act`, CR 118.12).
fn act(asked: &Asked, yes: &[String], no: &[String]) -> Vec<Effect> {
    let yes = lowered(yes).expect("the act and what follows lower");
    let no = if no.is_empty() { Vec::new() } else { lowered(no).expect("what follows a no lowers") };
    let cond = gx_ir::flow::Cond::Can(Box::new(yes[0].clone()));
    let then = match asked {
        Asked::Nobody => yes,
        Asked::You if no.is_empty() => vec![Effect::May(yes)],
        Asked::You => vec![Effect::MayElse(Box::new([yes, no.clone()]))],
        Asked::Them(who) => vec![Effect::MayByElse(*who, Box::new([yes, no.clone()]))],
    };
    vec![Effect::If { cond, then, otherwise: no }]
}

fn draw_of(who: &str) -> String {
    eff("Draw", &format!(r#"{{"amount":{},"players":{}}}"#, constant(1), one(who)), NONE)
}

fn refused(ins: &[String]) -> String {
    lowered(ins).err().unwrap_or_else(|| panic!("lowers, but should not"))
}

/// Each other shape is an act with a test in front, or keeps the shared lowering's refusal.
#[test]
fn every_other_shape_is_an_act_or_refused() {
    let then = [discard(1)];
    // not optional and another payer are acts; a second cost part is refused
    assert_eq!(lowered(&[pay(&draw_part(1), false, YOU), if_paid(&then, &[])]), Ok(act(&Asked::Nobody, &[of_you("Draw", 1), discard(1)], &[])));
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    assert_eq!(lowered(&[pay(&draw_part(1), true, target), if_paid(&then, &[])]), Ok(act(&Asked::Them(PlayerRef::Target(0)), &[draw_of(target), discard(1)], &[])));
    let two = format!("{},{}", draw_part(1), draw_part(1));
    assert!(refused(&[pay(&two, true, YOU), if_paid(&then, &[])]).contains("CostPart::Draw"));
    // a second payment in the list
    let again = [pay(&draw_part(1), true, YOU), if_paid(&then, &[]), pay(&draw_part(1), true, YOU)];
    assert!(refused(&again).contains("CostPart::Draw"));
    // an action on a target is an act; a reveal of a player is none
    let on_target = eff(
        "GainLife",
        &format!(r#"{{"amount":{},"players":{}}}"#, constant(1), one(target)),
        NONE,
    );
    let part = action_part(std::slice::from_ref(&on_target), YOU);
    assert_eq!(lowered(&[pay(&part, true, YOU), if_paid(&then, &[])]), Ok(act(&Asked::You, &[on_target, discard(1)], &[])));
    let reveal = eff("Reveal", &format!(r#"{{"objects":{}}}"#, one(YOU)), NONE);
    let part = action_part(&[reveal], YOU);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("Operation::Reveal"));
    // the action of another player
    let part = action_part(&[of_you("GainLife", 1)], target);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&then, &[])]).contains("CostPart::PlayerAction"));
}

fn faces(ids: &[&str]) -> Option<Vec<FaceRec>> {
    let (_, faces) = named_faces::faces(release, include_str!("pay_by_doing.rs"))?;
    let mut out = Vec::new();
    for f in faces {
        if ids.contains(&f.oracle_id.as_str()) {
            out.push(f.clone());
        }
    }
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

fn if_not_paid(then: &[String], otherwise: &[String]) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Not","args":{{"kind":"PaymentChosen","args":0}}}},"otherwise":{{"instructions":[{}]}},"then":{{"instructions":[{}]}}}}}}"#,
        otherwise.join(","),
        then.join(",")
    )
}

fn else_of(first: &[String], second: &[String]) -> Vec<Effect> {
    let first = lowered(first).expect("the first list lowers");
    let second = lowered(second).expect("the second list lowers");
    vec![Effect::MayElse(Box::new([first, second]))]
}

/// "If you don't" is a `Not` of the payment, or the `otherwise` arm of the
/// `If` on it: both lower to one `MayElse` whose second list is the no (CR
/// 608.2c, 608.2d). The action and what follows "if you do" are the first.
#[test]
fn if_you_dont_is_the_second_list_of_a_may_else() {
    let act = pay(&action_part(&[of_you("GainLife", 3)], YOU), true, YOU);
    let got = lowered(&[act.clone(), if_not_paid(&[of_you("Draw", 1)], &[])]).expect("lowers");
    assert_eq!(got, else_of(&[of_you("GainLife", 3)], &[of_you("Draw", 1)]));
    // both arms spelled out: "if you do, a; if you don't, b"
    let got = lowered(&[act, if_paid(&[of_you("Draw", 2)], &[of_you("Draw", 1)])]).expect("lowers");
    assert_eq!(got, else_of(&[of_you("GainLife", 3), of_you("Draw", 2)], &[of_you("Draw", 1)]));
    // a draw part is an action too
    let got = lowered(&[pay(&draw_part(1), true, YOU), if_not_paid(&[of_you("GainLife", 1)], &[])]).expect("lowers");
    assert_eq!(got, else_of(&[of_you("Draw", 1)], &[of_you("GainLife", 1)]));
}

/// A discard or a pick of several cards is asked about only when it can be done. One card is one
/// question (CR 118.12a).
#[test]
fn a_discard_or_a_pick_of_several_with_an_else_arm_is_tested_first() {
    let part = action_part(&[discard_hand(0)], YOU);
    let no = [of_you("Draw", 1)];
    assert_eq!(lowered(&[pay(&part, true, YOU), if_not_paid(&no, &[])]), Ok(act(&Asked::You, &[discard_hand(0)], &no)));
    let two = pick_from_hand(0).replace(r#"{"kind":"Constant","args":1}"#, r#"{"kind":"Constant","args":2}"#);
    let part = action_part(&[two.clone(), put_picked_on_bottom(0)], YOU);
    assert_eq!(lowered(&[pay(&part, true, YOU), if_not_paid(&no, &[])]), Ok(act(&Asked::You, &[two, put_picked_on_bottom(0)], &no)));
    let one = [pick_from_hand(0), put_picked_on_bottom(0)];
    let part = action_part(&one, YOU);
    let got = lowered(&[pay(&part, true, YOU), if_not_paid(&no, &[])]).expect("lowers");
    assert_eq!(got, else_of(&one, &no));
    // a payment in the else arm, or a second payment after the pair
    let act = pay(&action_part(&[of_you("GainLife", 1)], YOU), true, YOU);
    let again = [act.clone(), if_not_paid(&no, &[]), act.clone()];
    assert!(refused(&again).contains("CostPart::PlayerAction"));
    let inner = if_not_paid(std::slice::from_ref(&act), &[]);
    assert!(refused(&[act, inner]).contains("CostPart::PlayerAction"));
}

fn lose_life_of(who: &str) -> String {
    eff("LoseLife", &format!(r#"{{"amount":{},"players":{}}}"#, constant(3), one(who)), NONE)
}

/// "You may have target player lose 3 life": the controller chooses, the
/// target player is the one the action acts on: one `May`. An action on
/// another player than the doer is refused, and so is a doer that is
/// not the one the action acts on.
#[test]
fn a_target_player_is_the_doer_of_a_life_loss() {
    let on = |who: &str, doer: &str| pay(&action_part(&[lose_life_of(who)], doer), true, YOU);
    let got = lowered(&[on(TARGET, TARGET), if_paid(&[of_you("Draw", 1)], &[])]).expect("lowers");
    assert_eq!(got, may(&[lose_life_of(TARGET), of_you("Draw", 1)]));
    assert!(refused(&[on(YOU, TARGET), if_paid(&[], &[])]).contains("CostPart::PlayerAction"));
    let other = r#"{"kind":"Target","args":{"index":1,"slot":1}}"#;
    assert!(refused(&[on(other, TARGET), if_paid(&[], &[])]).contains("CostPart::PlayerAction"));
    // a target doer of an action that is not a change of one player's life or cards
    let burn = eff("Destroy", &format!(r#"{{"objects":{},"regeneration":true}}"#, one(TARGET)), NONE);
    let part = action_part(&[burn], TARGET);
    assert!(refused(&[pay(&part, true, YOU), if_paid(&[], &[])]).contains("CostPart::PlayerAction"));
}

const TARGET_DOER: &str = "154104b7-4125-4276-8bc7-9a6edfe48cb9";
const ELSE_ARM: &str = "c6901a89-ac7d-4797-a027-97bb1cf42e60";

/// The two real faces, a life loss by a target player and an "if you don't"
/// return, lower.
#[test]
fn real_faces_of_a_target_doer_and_an_else_arm_lower() {
    let Some(fs) = faces(&[TARGET_DOER, ELSE_ARM]) else { return };
    for id in [TARGET_DOER, ELSE_ARM] {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            judged(f).unwrap_or_else(|e| panic!("{id} refused: {e:?}"));
        }
        assert!(seen > 0, "the release has {id}");
    }
}

const CONTROLLER: &str = r#"{"kind":"ControllerOf","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;

fn damage_to(who: &str, n: u32) -> String {
    let a = format!(
        r#"{{"additional":[],"amount":{},"preventable":true,"recipients":{{"kind":"Players","args":{}}},"rider":null,"source":{{"kind":"Source"}}}}"#,
        constant(n),
        one(who)
    );
    eff("DealDamage", &a, NONE)
}

/// "Destroy it unless its controller has it deal 2 damage to them": the
/// controller of the target is the payer, asked in the controller's place; the
/// damage to them is the yes, the destroy is the no (CR 118.12, 608.2c,
/// 608.2d). A "may" with no else arm is one `MayBy`.
#[test]
fn a_payment_by_the_controller_of_a_target_is_a_may_by_else() {
    let who = PlayerRef::ControllerOf(gx_ir::filter::ObjRef::Target(0));
    let paid = pay(&action_part(&[damage_to(CONTROLLER, 2)], CONTROLLER), true, CONTROLLER);
    let got = lowered(&[paid.clone(), if_not_paid(&[destroy_target()], &[])]).expect("lowers");
    let first = lowered(&[damage_to(CONTROLLER, 2)]).expect("the damage lowers");
    let second = lowered(&[destroy_target()]).expect("the destroy lowers");
    assert_eq!(got, vec![Effect::MayByElse(who, Box::new([first.clone(), second]))]);
    // "if they do, ...": no else arm
    let got = lowered(&[paid.clone(), if_paid(&[of_you("Draw", 1)], &[])]).expect("lowers");
    let mut both = first.clone();
    both.extend(lowered(&[of_you("Draw", 1)]).expect("lowers"));
    assert_eq!(got, vec![Effect::MayBy(who, both)]);
    // damage to someone else than the payer, a payer who is not the doer, a
    // payment the payer is not asked about (not optional) and an action that
    // is not the payer's own are acts, but for a doer nobody asked
    let to_you = pay(&action_part(&[damage_to(YOU, 2)], CONTROLLER), true, CONTROLLER);
    assert_eq!(lowered(&[to_you, if_not_paid(&[destroy_target()], &[])]), Ok(act(&Asked::Them(who), &[damage_to(YOU, 2)], &[destroy_target()])));
    let by_you = pay(&action_part(&[damage_to(CONTROLLER, 2)], YOU), true, CONTROLLER);
    assert!(refused(&[by_you, if_not_paid(&[destroy_target()], &[])]).contains("CostPart::PlayerAction"));
    let forced = pay(&action_part(&[damage_to(CONTROLLER, 2)], CONTROLLER), false, CONTROLLER);
    assert_eq!(lowered(&[forced, if_not_paid(&[destroy_target()], &[])]), Ok(act(&Asked::Nobody, &[damage_to(CONTROLLER, 2)], &[destroy_target()])));
    let gain = of_you("GainLife", 2);
    let you_do = pay(&action_part(&[gain], CONTROLLER), true, CONTROLLER);
    assert_eq!(lowered(&[you_do, if_not_paid(&[destroy_target()], &[])]), Ok(act(&Asked::Them(who), &[of_you("GainLife", 2)], &[destroy_target()])));
}

const UNLESS_DAMAGE: [&str; 6] = [
    "3260bede-d78d-41a6-8fe1-95ce14a2ba8c",
    "533b107c-fd66-45ef-b74e-e6bd9b75ea8f",
    "5967c3d3-2ef1-4496-b51c-23478fa77f09",
    "a896cedb-f10a-48ac-82e7-6ae1e8b5a439",
    "d955a26a-d474-4dff-9eba-69fcfe92d8ae",
    "e6681d22-821a-47c8-9c0d-042a7d44f843",
];
/// The damage goes, by the data, to the controller of the ability, not the payer: held off by name.
const DAMAGE_TO_CONTROLLER: &str = "74f4743b-06a9-48e3-9fdf-27a56660ac8e";

/// The six real faces of "unless its controller has it deal damage to them"
/// lower; the one whose damage goes to the other player is held off.
#[test]
fn real_faces_of_a_payment_by_a_controller_do_not_refuse_the_action() {
    let ids: Vec<&str> = UNLESS_DAMAGE.iter().copied().chain([DAMAGE_TO_CONTROLLER]).collect();
    let Some(fs) = faces(&ids) else { return };
    for id in ids {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            let no = judged(f).err().unwrap_or_default().join(" ");
            assert!(!no.contains("CostPart::PlayerAction"), "{id}: {no}");
            assert_eq!(no.contains("card data"), id == DAMAGE_TO_CONTROLLER, "{id}: {no}");
        }
        assert!(seen > 0, "the release has {id}");
    }
}

/// A target player makes the payment (CR 118.12, 608.2c, 608.2d): the damage to
/// themselves is the yes and the else arm is the no; or what they have the
/// controller do (the doer is the controller, the payer a target opponent).
/// One `MayByElse` asking that player, the question a "may" with no else
/// arm being one `MayBy`.
#[test]
fn a_payment_by_a_target_player_is_a_may_by_else() {
    let who = PlayerRef::Target(0);
    // the payer has the source deal damage to them
    let own = pay(&action_part(&[damage_to(TARGET, 4)], TARGET), true, TARGET);
    let dmg = lowered(&[damage_to(TARGET, 4)]).expect("the damage lowers");
    let got = lowered(&[own.clone(), if_not_paid(&[of_you("Draw", 3)], &[])]).expect("lowers");
    let rest = lowered(&[of_you("Draw", 3)]).expect("lowers");
    assert_eq!(got, vec![Effect::MayByElse(who, Box::new([dmg, rest]))]);
    // the payer has the controller draw: the doer is the controller
    let draw = pay(&action_part(&[of_you("Draw", 1)], YOU), true, TARGET);
    let got = lowered(&[draw.clone(), if_not_paid(&[lose_life_of(TARGET)], &[])]).expect("lowers");
    let yes = lowered(&[of_you("Draw", 1)]).expect("lowers");
    let no = lowered(&[lose_life_of(TARGET)]).expect("lowers");
    assert_eq!(got, vec![Effect::MayByElse(who, Box::new([yes.clone(), no]))]);
    let got = lowered(&[draw, if_paid(&[], &[])]).expect("lowers");
    assert_eq!(got, vec![Effect::MayBy(who, yes)]);
    // an action on a player other than the payer, a payment not optional and a
    // doer that is neither the payer nor the controller: only the second is an act
    let other = r#"{"kind":"Target","args":{"index":1,"slot":1}}"#;
    let to_other = pay(&action_part(&[damage_to(other, 4)], TARGET), true, TARGET);
    assert!(refused(&[to_other, if_not_paid(&[], &[])]).contains("shape:target index"));
    let forced = pay(&action_part(&[damage_to(TARGET, 4)], TARGET), false, TARGET);
    assert_eq!(lowered(&[forced, if_not_paid(&[], &[])]), Ok(act(&Asked::Nobody, &[damage_to(TARGET, 4)], &[])));
    let third = pay(&action_part(&[of_you("Draw", 1)], other), true, TARGET);
    assert!(refused(&[third, if_not_paid(&[], &[])]).contains("CostPart::PlayerAction"));
}

const BY_TARGET: [&str; 5] = [
    "7f61a2a6-2fe2-48ec-8e2e-74d147be0a0a",
    "abfdfae5-61aa-42d6-9c8e-83fda59de233",
    "b52788ff-9956-400a-bf26-17e58f673af0",
    "ca507eea-1b04-4488-813e-ca970640e227",
    "edce515d-828e-49ae-8651-6d14f7470a62",
];

/// The real faces of a payment by a target player no longer refuse the action.
#[test]
fn real_faces_of_a_payment_by_a_target_player_do_not_refuse_the_action() {
    let Some(fs) = faces(&BY_TARGET) else { return };
    for id in BY_TARGET {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            let no = judged(f).err().unwrap_or_default().join(" ");
            assert!(!no.contains("CostPart::PlayerAction"), "{id}: {no}");
        }
        assert!(seen > 0, "the release has {id}");
    }
}

const MILLED: [&str; 2] = ["2b6cb199-1564-4214-b24f-624dc962c907", "8134f3fd-197a-4b44-a370-311cc955dea3"];

fn mill(n: u32) -> String {
    eff("Mill", &format!(r#"{{"amount":{},"players":{}}}"#, constant(n), one(YOU)), 0)
}

/// A choice of one card of
/// the milled cards (the `Transition` of effect 0) and its move.
fn pick_milled(from: &str) -> Vec<String> {
    let objects = format!(
        r#"{{"kind":"Matching","args":{{"filter":{{"kind":"CardType","args":"Land"}},"objects":{from}}}}}"#
    );
    let count = format!(r#"{{"Exactly":{}}}"#, constant(1));
    let choose = format!(r#"{{"constraints":[],"count":{count},"objects":{objects},"player":{YOU}}}"#);
    let selected = r#"{"kind":"Selected","args":1}"#;
    let put = format!(r#"{{"destination":{{"OwnersHand":{{"counters":[],"states":[]}}}},"objects":{selected},"qualifiers":[]}}"#);
    vec![eff("ChooseObjects", &choose, 1), eff("Move", &put, NONE)]
}

fn after_mill() -> String {
    r#"{"kind":"Transition","args":{"phase":"After","result":0}}"#.to_string()
}

fn counter() -> String {
    let place = format!(
        r#"{{"amount":{},"kind":{{"PowerToughness":[1,1]}},"recipients":{{"kind":"Objects","args":{{"kind":"One","args":{{"kind":"Source"}}}}}},"selection":null}}"#,
        constant(1)
    );
    eff("PutCounters", &format!(r#"{{"placements":[{place}]}}"#), NONE)
}

/// The optional pick of a land card from the milled ones, else a
/// +1/+1 counter": the pick of one milled card is the "may" (one pick list) and
/// the second list is the else arm (CR 118.12, 608.2c, 608.2d).
#[test]
fn a_pick_among_milled_cards_with_an_else_arm_is_one_may_else() {
    let pick = pay(&action_part(&pick_milled(&after_mill()), YOU), true, YOU);
    let got = lowered(&[mill(3), pick.clone(), if_not_paid(&[counter()], &[])]).expect("lowers");
    let first = lowered(&[mill(3)]).expect("the mill lowers");
    let [Effect::Mill(..)] = first.as_slice() else { panic!("{first:?}") };
    let [mill_fx, Effect::MayElse(arms)] = got.as_slice() else { panic!("a mill and one MayElse: {got:?}") };
    assert_eq!(mill_fx, &first[0]);
    assert!(matches!(arms[0].as_slice(), [Effect::ChooseCards(_)]), "{arms:?}");
    assert_eq!(arms[1], lowered(&[counter()]).unwrap());
    // "if you do" with a then arm and no else arm is a plain May over the pick and the rest
    let got = lowered(&[mill(3), pick.clone(), if_paid(&[counter()], &[])]).expect("lowers");
    assert!(matches!(got.as_slice(), [_, Effect::May(_)]), "{got:?}");
    // a pick that reads no mill (a bare after-phase read of nothing) is refused;
    // a pick from the hand with an else arm is an act
    let hand_pick = pay(&action_part(&pick_milled(&hand()), YOU), true, YOU);
    assert_eq!(lowered(&[mill(3), hand_pick, if_not_paid(&[counter()], &[])]), Ok([first, act(&Asked::You, &pick_milled(&hand()), &[counter()])].concat()));
    // the payer is another player: refused
    let other = pay(&action_part(&pick_milled(&after_mill()), YOU), true, CONTROLLER);
    assert!(refused(&[mill(3), other, if_not_paid(&[counter()], &[])]).contains("CostPart::PlayerAction"));
}

/// The real faces of the milled pick lower.
#[test]
fn real_faces_of_a_pick_among_milled_cards_lower() {
    let Some(fs) = faces(&MILLED) else { return };
    for id in MILLED {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            judged(f).unwrap_or_else(|e| panic!("{id} refused: {e:?}"));
        }
        assert!(seen > 0, "the release has {id}");
    }
}

fn discard_of(who: &str, result: u32) -> String {
    eff("Discard", &format!(r#"{{"amount":{},"players":{},"random":false}}"#, constant(2), one(who)), result)
}

/// "Counter it unless its controller discards two cards": the controller of
/// the target is asked, the discard is the yes and the counter is the no. The
/// discard is theirs and no step reads it, so the else arm is fine; a discard
/// a later step reads, or a discard of the ability's controller with an else
/// arm, is asked about only when it can be done (CR 118.12, 608.2c, 608.2d).
#[test]
fn a_payment_by_discarding_of_the_controller_of_a_target_is_a_may_by_else() {
    let who = PlayerRef::ControllerOf(gx_ir::filter::ObjRef::Target(0));
    let part = action_part(&[discard_of(CONTROLLER, NONE)], CONTROLLER);
    let paid = pay(&part, true, CONTROLLER);
    let got = lowered(&[paid.clone(), if_not_paid(&[destroy_target()], &[])]).expect("lowers");
    let first = lowered(&[discard_of(CONTROLLER, NONE)]).expect("the discard lowers");
    let second = lowered(&[destroy_target()]).expect("the destroy lowers");
    assert_eq!(got, vec![Effect::MayByElse(who, Box::new([first, second]))]);
    let read = pay(&action_part(&[discard_of(CONTROLLER, 3)], CONTROLLER), true, CONTROLLER);
    assert_eq!(lowered(&[read, if_not_paid(&[destroy_target()], &[])]), Ok(act(&Asked::Them(who), &[discard_of(CONTROLLER, 3)], &[destroy_target()])));
    let yours = pay(&action_part(&[discard_of(YOU, NONE)], YOU), true, YOU);
    assert_eq!(lowered(&[yours, if_not_paid(&[destroy_target()], &[])]), Ok(act(&Asked::You, &[discard_of(YOU, NONE)], &[destroy_target()])));
}

const BY_DISCARD_OR_TOKENS: [&str; 2] = [
    "904f9e0c-cb7f-4611-8bf7-2e408e8ab237",
    "c08e0958-8fa2-49c7-ab17-a70dfc1ef33a",
];

/// The real counter that its target's controller may avoid by discarding their
/// hand, and the real creature whose target opponent may have its controller
/// create tokens (a token with abilities of its own), lower.
#[test]
fn real_faces_of_a_discard_payment_and_a_token_payment_lower() {
    let Some(fs) = faces(&BY_DISCARD_OR_TOKENS) else { return };
    for id in BY_DISCARD_OR_TOKENS {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            judged(f).unwrap_or_else(|e| panic!("{id} refused: {e:?}"));
        }
        assert!(seen > 0, "the release has {id}");
    }
}

const ATTACH: &str = "0d5bbde7-6f33-4708-b3ab-34d4528af649";

fn attach(attachments: &str, host: &str) -> String {
    eff("Attach", &format!(r#"{{"attachments":{attachments},"host":{host}}}"#), NONE)
}

/// "You may attach it to target creature you control; if you do, ..." is one
/// `May` over the attach and the rest; an attach of anything but the source, or
/// to a host that is no target, keeps its refusal (CR 701.3a, 608.2d).
#[test]
fn an_attach_of_the_source_to_a_target_is_one_may() {
    let you_gain = of_you("GainLife", 2);
    let part = action_part(&[attach(&one(r#"{"kind":"Source"}"#), TARGET)], YOU);
    let got = lowered(&[pay(&part, true, YOU), if_paid(std::slice::from_ref(&you_gain), &[])]).expect("lowers");
    assert_eq!(got, may(&[attach(&one(r#"{"kind":"Source"}"#), TARGET), you_gain.clone()]));
    let loose = action_part(&[attach(&one(r#"{"kind":"Source"}"#), &one(YOU))], YOU);
    assert!(refused(&[pay(&loose, true, YOU), if_paid(std::slice::from_ref(&you_gain), &[])]).contains("ObjectRef::One"));
    let picked = r#"{"kind":"Selected","args":3}"#;
    let other = action_part(&[attach(&one(picked), TARGET)], YOU);
    assert!(refused(&[pay(&other, true, YOU), if_paid(&[you_gain], &[])]).contains("ObjectRef::Selected"));
}

/// The real Equipment whose enter trigger may attach it to a creature lowers.
#[test]
fn real_face_of_an_optional_attach_lowers() {
    let Some(fs) = faces(&[ATTACH]) else { return };
    let mut seen = 0;
    for f in fs.iter().filter(|f| f.oracle_id == ATTACH) {
        seen += 1;
        judged(f).unwrap_or_else(|e| panic!("{ATTACH} refused: {e:?}"));
    }
    assert!(seen > 0, "the release has {ATTACH}");
}

const COUNTER_FACES: [&str; 5] = [
    "176c0ca2-0ca1-45e2-8412-86de5dbead48",
    "4b1c5278-76a9-4c96-b13a-0737aefb79d9",
    "8771e241-e69b-4e21-9108-223a9488e9c7",
    "e4190320-5854-479e-be11-a5d5ef3db6a6",
    "83856c3a-652e-4afc-9dc0-0072324ac36f",
];

/// A real activation cost that puts a counter on a creature: no pair, so a part of the cost.
const COUNTER_COST: &str = "860affd6-8f48-4630-b613-d147299b0355";

/// An optional placement of a counter, then a step after a yes (CR 122.1, 118.12): the
/// release's optional `PutCounters` cost part and the `If` on it lower; a
/// counter paid to activate (no pair) is a part of its cost.
#[test]
fn real_faces_of_an_optional_counter_placement_lower() {
    let mut ids = COUNTER_FACES.to_vec();
    ids.push(COUNTER_COST);
    let Some(fs) = faces(&ids) else { return };
    for id in ids {
        let mut seen = 0;
        for f in fs.iter().filter(|f| f.oracle_id == id) {
            seen += 1;
            let r = judged(f);
            if id == COUNTER_COST {
                let text = format!("{:?}", r.expect("a paid counter lowers"));
                assert!(text.contains("PutCountersOn {"), "{text}");
            } else {
                r.unwrap_or_else(|e| panic!("{id} refused: {e:?}"));
            }
        }
        assert!(seen > 0, "the release has {id}");
    }
}

/// An act that no cost part spells, with what follows "if you do", is an `If` of whether it can be done
/// around the "you may" (CR 118.12); one no player is asked about has no "you may" in it.
#[test]
fn an_act_is_a_question_of_whether_it_can_be_done() {
    const ASKED: &str = "aa9bde06-098c-41b3-b816-49daacc02c50";
    const TOLD: &str = "a5dfa7ad-9637-4da8-9ed2-0ac863617d9a";
    let Some(fs) = faces(&[ASKED, TOLD]) else { return };
    assert_eq!(fs.len(), 2);
    for f in &fs {
        let ir = format!("{:?}", judged(f).expect("lowers"));
        assert!(ir.contains("cond: Can("), "{ir}");
        assert_eq!(ir.contains("then: [May(["), f.oracle_id == ASKED, "{ir}");
    }
}

/// CR 118.12, 608.2d: exiled cards put into their owners' graveyards are one choice of all of them and one
/// move; from a zone that is not the exile, or a count that is no number, the payment stays refused.
#[test]
fn exiled_cards_put_into_graveyards_are_one_pick_and_one_move() {
    let then = [of_you("Draw", 1)];
    let from = |zone: &str| {
        format!(
            r#"{{"ExiledToGraveyard":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Shared":"{zone}"}}}}}}}}"#
        )
    };
    let two = format!(
        r#"{{"Repeated":{{"part":{},"times":{}}}}}"#,
        from("Exile"),
        constant(2)
    );
    for part in [from("Exile"), two] {
        let ir = format!(
            "{:?}",
            lowered(&[pay(&part, true, YOU), if_paid(&then, &[])]).expect("lowers")
        );
        assert!(ir.contains("cond: Can(") && ir.contains("Exile"), "{ir}");
    }
    let stack = refused(&[pay(&from("Stack"), true, YOU), if_paid(&then, &[])]);
    assert!(stack.contains("ExiledToGraveyard"), "{stack}");
}
