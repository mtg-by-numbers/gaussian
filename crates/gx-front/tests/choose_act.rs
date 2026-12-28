//! One player chooses `n` permanents they control, then the choice is acted on
//! (`gx_front::lower::lanes::choose_act`, CR 608.2d, 609.3): `ChooseObjects` +
//! `Move`, `Destroy` or `SetTapped` of `Selected` lowers to `Effect::ChooseAct`
//! with the control conjunct taken out; every other shape keeps a refusal.
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::effect::{ChooseAct, ChooseActKind, Destination, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef, Prop, Zone};
use gx_front::ir::players::Seats;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
const EVENT: &str = r#"{"kind":"EventSubject"}"#;

fn controlled_by(p: &str) -> String {
    format!(r#"{{"kind":"ControlledBy","args":{{"kind":"One","args":{p}}}}}"#)
}

fn creature_of(p: &str) -> String {
    format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{}]}}"#,
        controlled_by(p)
    )
}

fn choose(player: &str, filter: &str, count: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{"player":{player},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","filter":{filter},"scope":{{"Shared":"Battlefield"}}}}}},"count":{count},"constraints":[]}}}}}}}}"#
    )
}

fn act(op: &str, a: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"{op}","args":{a}}}}}}}"#
    )
}

const SEL: &str = r#"{"kind":"Selected","args":0}"#;

fn destroy() -> String {
    act(
        "Destroy",
        &format!(r#"{{"objects":{SEL},"regeneration":true}}"#),
    )
}

fn untap() -> String {
    act("SetTapped", &format!(r#"{{"objects":{SEL},"tapped":false}}"#))
}

fn to(dest: &str) -> String {
    act(
        "Move",
        &format!(r#"{{"objects":{SEL},"destination":{dest},"qualifiers":[]}}"#),
    )
}

fn n_of(n: u32) -> String {
    format!(r#"{{"AsManyAsCan":{{"kind":"Constant","args":{n}}}}}"#)
}

fn body(ins: &[String]) -> Result<Vec<Effect>, String> {
    let b = json(&format!(r#"{{"instructions":[{}]}}"#, ins.join(",")));
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

fn one(ins: &[String]) -> ChooseAct {
    let got = body(ins);
    let Ok(effects) = got else {
        panic!("lowers: {got:?}");
    };
    let [Effect::ChooseAct(x)] = effects.as_slice() else {
        panic!("one ChooseAct, got {effects:?}");
    };
    (**x).clone()
}

fn creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    }
}

/// CR 608.2d: "target opponent chooses a creature they control. Destroy it."
#[test]
fn a_targets_choice_is_destroyed_and_the_control_conjunct_goes() {
    let x = one(&[choose(TARGET, &creature_of(TARGET), &n_of(1)), destroy()]);
    assert_eq!(x.player, PlayerRef::Target(0));
    assert_eq!(x.set, creatures());
    assert_eq!((x.n, x.act), (1, ChooseActKind::Destroy));
}

/// A count of two to the library top; the event's player untaps.
#[test]
fn the_library_and_untap_acts_lower() {
    let top = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Top"}}"#;
    let x = one(&[choose(YOU, &creature_of(YOU), &n_of(2)), to(top)]);
    assert_eq!((x.n, x.act), (2, ChooseActKind::Move(Destination::LibraryTop)));
    let x = one(&[choose(EVENT, &creature_of(EVENT), &n_of(1)), untap()]);
    assert_eq!((x.player, x.act), (PlayerRef::EventSubject, ChooseActKind::Untap));
}

/// "Target opponent exiles a creature they control with the greatest mana
/// value among creatures they control": the greatest-value conjunct becomes a
/// compare against the set's own maximum, the control conjunct goes (CR 608.2d).
fn greatest(highest: bool, who: &str) -> String {
    let among = format!(
        r#"{{"kind":"Zone","args":{{"kind":"Permanent","filter":{},"scope":{{"Shared":"Battlefield"}}}}}}"#,
        creature_of(who)
    );
    format!(
        r#"{{"kind":"Extreme","args":{{"among":{among},"highest":{highest},"property":"ManaValue"}}}}"#
    )
}

#[test]
fn a_greatest_value_choice_compares_with_the_sets_maximum() {
    let exile = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
    let x = one(&[choose(TARGET, &greatest(true, TARGET), &n_of(1)), to(exile)]);
    assert_eq!(x.player, PlayerRef::Target(0));
    let ObjSet::Zone { filter: Filter::AllOf(outer), .. } = &x.set else {
        panic!("a battlefield set: {:?}", x.set);
    };
    let [Filter::Permanent, Filter::AllOf(fs)] = outer.as_slice() else {
        panic!("{outer:?}");
    };
    assert_eq!(fs[0], Filter::Type(CardType::Creature), "{fs:?}");
    assert!(
        matches!(&fs[1], Filter::Compare(Prop::ManaValue, Cmp::Eq, Num::Expr(_))),
        "{fs:?}"
    );
    // The chooser's own set: no control conjunct on the choice, one in the maximum.
    let text = format!("{fs:?}");
    assert_eq!(text.matches("TargetPlayer(0)").count(), 1, "{text}");
}

/// The least value, another player's set and a set of the controller's own
/// but another player choosing keep their refusal.
#[test]
fn a_superlative_of_another_shape_keeps_its_refusal() {
    let exile = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
    for (label, who, chooser, highest) in [
        ("lowest", TARGET, TARGET, false),
        ("the controller picks among theirs", TARGET, YOU, true),
        ("another player chooses among yours", YOU, TARGET, true),
    ] {
        let got = body(&[choose(chooser, &greatest(highest, who), &n_of(1)), to(exile)]);
        assert!(got.is_err(), "{label}: {got:?}");
    }
}

/// A set that does not say the chooser controls it, or says another player does,
/// a later read of the result, and any other count or act keep their refusal.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let any = r#"{"kind":"CardType","args":"Creature"}"#;
    let up_to = r#"{"UpTo":{"kind":"Constant","args":1}}"#;
    for (label, got) in [
        ("no control conjunct", body(&[choose(TARGET, any, &n_of(1)), destroy()])),
        (
            "another player's",
            body(&[choose(TARGET, &creature_of(YOU), &n_of(1)), destroy()]),
        ),
        (
            "up to",
            body(&[choose(TARGET, &creature_of(TARGET), up_to), destroy()]),
        ),
        (
            "a read of the result",
            body(&[choose(TARGET, &creature_of(TARGET), &n_of(1)), destroy(), destroy()]),
        ),
    ] {
        // Refused, or the plain pick of `pick_set.rs`.
        let plain = matches!(got.as_deref(), Ok([Effect::Pick(_), ..]));
        assert!(got.is_err() || plain, "{label}: {got:?}");
    }
}

// "You may choose N of your things and act on them. When you do, ..." (CR 118.12,
// 603.12, 608.2d): the choice and its act lower as a pair inside an `Optional`,
// and the reflexive trigger names the act's result.

const UNTAPPED: &str = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},{"kind":"Not","args":{"kind":"Tapped"}}]}"#;

fn mill_trigger(performed: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"ReflexiveTrigger","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Mill","args":{{"amount":{{"kind":"Constant","args":3}},"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}}}}}]}},"condition":null,"performed":{performed}}}}}}}}}"#
    )
}

/// The effects of "you may <ins>" as a triggered ability's body.
fn optional(ins: &[String]) -> Result<Vec<Effect>, String> {
    let a = json(&format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"kind":"Optional","args":{{"body":{{"instructions":[{}]}},"decider":{{"kind":"AbilityController"}}}}}}]}},"event":{{"ZoneChange":{{"from":null,"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},"to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}"#,
        ins.join(",")
    ));
    match ability::ability(&a)? {
        gx_front::ir::ability::Ability::Triggered { body, .. } => Ok(body.effects),
        other => panic!("a trigger, got {other:?}"),
    }
}

fn yard(n: u32) -> String {
    let scope = format!(r#"{{"Players":{{"players":{{"kind":"One","args":{YOU}}},"zone":"Graveyard"}}}}"#);
    let objects = format!(r#"{{"kind":"Zone","args":{{"kind":"Card","filter":{{"kind":"Any"}},"scope":{scope}}}}}"#);
    format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{"player":{YOU},"objects":{objects},"count":{},"constraints":[]}}}}}}}}"#,
        n_of(n)
    )
}

/// An act whose result the trigger names (result 1).
fn named(act: String) -> String {
    act.replace(r#""result":4294967295"#, r#""result":1"#)
}

/// "You may tap two untapped creatures you control. When you do, ..." was refused.
#[test]
fn a_tap_of_two_then_when_you_do_lowers_as_the_pair_with_its_trigger() {
    let tap = act("SetTapped", &format!(r#"{{"objects":{SEL},"tapped":true}}"#));
    let got = optional(&[choose(YOU, UNTAPPED, &n_of(2)), named(tap), mill_trigger(1)]);
    let Ok(effects) = got else { panic!("lowers: {got:?}") };
    let [Effect::May(steps)] = effects.as_slice() else {
        panic!("one May, got {effects:?}");
    };
    let [Effect::ChooseAct(x), Effect::Reflexive { after: 0, .. }] = steps.as_slice() else {
        panic!("pair then trigger, got {steps:?}");
    };
    assert_eq!((x.player, x.n, x.act), (PlayerRef::You, 2, ChooseActKind::Tap));
}

/// Two cards of the graveyard exiled, or one land to the hand: the same pair, then the trigger.
#[test]
fn an_exile_or_a_land_to_the_hand_then_when_you_do_lowers_with_its_trigger() {
    let exile = to(r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#);
    let land = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Land"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;
    let hand = to(r#"{"OwnersHand":{"counters":[],"states":[]}}"#);
    for (ins, want) in [
        ([yard(2), named(exile)], "May([ChooseCards("),
        ([choose(YOU, land, &n_of(1)), named(hand)], "May([ChooseMove {"),
    ] {
        let got = optional(&[ins[0].clone(), ins[1].clone(), mill_trigger(1)]);
        let s = format!("{:?}", got.expect("lowers"));
        assert!(s.contains(want) && s.contains("Reflexive { after: 0"), "{s}");
    }
}

/// A later reader of what the act chose (not just that it was done) refuses.
#[test]
fn a_later_reader_of_the_chosen_objects_keeps_its_refusal() {
    let tap = act("SetTapped", &format!(r#"{{"objects":{SEL},"tapped":true}}"#));
    let reads = act("Destroy", &format!(r#"{{"objects":{SEL},"regeneration":true}}"#));
    let got = optional(&[choose(YOU, UNTAPPED, &n_of(2)), named(tap), reads, mill_trigger(1)]);
    assert_eq!(got.err().as_deref(), Some("shape:choose act result read"));
}

// "Choose some creatures, destroy the rest" and "each player chooses a creature
// they control, return the rest" (CR 608.2d, 609.3, 101.4): a choice and an act on
// the other permanents of a set lower to `Effect::ChooseRest`.

use gx_front::ir::effect::{ChooseRest, RestChooser};

const NOT_CHOSEN: &str = r#"{"kind":"Not","args":{"kind":"InSet","args":{"kind":"Selected","args":0}}}"#;
const NOT_SAME: &str = r#"{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Result","args":{"index":0,"phase":"After","result":0}}}}"#;
const BOUND: &str = r#"{"kind":"Bound","args":0}"#;

fn up_to(n: u32) -> String {
    format!(r#"{{"UpTo":{{"kind":"Constant","args":{n}}}}}"#)
}

fn rest_act(op: &str, left_out: &str, extra: &str) -> String {
    act(
        op,
        &format!(
            r#"{{"objects":{{"kind":"Zone","args":{{"kind":"Permanent","filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{left_out}]}},"scope":{{"Shared":"Battlefield"}}}}}},{extra}}}"#
        ),
    )
}

fn each_choose(filter: &str, count: &str) -> String {
    format!(
        r#"{{"kind":"ForEachPlayer","args":{{"binding":0,"players":{{"kind":"All"}},"starting_with":null,"in_chosen_direction":false,"body":{{"instructions":[{}]}}}}}}"#,
        choose(BOUND, filter, count)
    )
}

fn rest_one(ins: &[String]) -> ChooseRest {
    let got = body(ins);
    let Ok(effects) = got else {
        panic!("lowers: {got:?}");
    };
    let [Effect::ChooseRest(x)] = effects.as_slice() else {
        panic!("one ChooseRest, got {effects:?}");
    };
    (**x).clone()
}

/// The controller picks up to one creature of any player and the others die.
#[test]
fn up_to_one_of_any_controller_and_the_rest_are_destroyed() {
    let x = rest_one(&[
        choose(YOU, r#"{"kind":"CardType","args":"Creature"}"#, &up_to(1)),
        rest_act("Destroy", NOT_SAME, r#""regeneration":true"#),
    ]);
    assert_eq!((x.chooser, x.n.clone(), x.up_to), (RestChooser::Any, Num::Fixed(1), true));
    assert_eq!((x.pick.clone(), x.rest.clone()), (creatures(), creatures()));
    assert_eq!(x.act, ChooseActKind::Destroy);
}

/// Each player picks one creature they control; the control conjunct goes and
/// the rest are returned to their owners' hands.
#[test]
fn each_player_chooses_their_own_and_the_rest_move() {
    let hand = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
    let x = rest_one(&[
        each_choose(&creature_of(BOUND), &n_of(1)),
        rest_act("Move", NOT_CHOSEN, &format!(r#""destination":{hand},"qualifiers":[]"#)),
    ]);
    assert_eq!((x.chooser, x.n.clone(), x.up_to), (RestChooser::EachControls, Num::Fixed(1), false));
    assert_eq!(x.pick, creatures());
    assert_eq!(x.act, ChooseActKind::Move(Destination::Hand));
}

/// Exactly one of any player's keeps its refusal, and so does a loop that does
/// not choose among what each player controls.
#[test]
fn a_rest_of_another_shape_keeps_its_refusal() {
    let creature = r#"{"kind":"CardType","args":"Creature"}"#;
    let rest = || rest_act("Destroy", NOT_SAME, r#""regeneration":true"#);
    for got in [
        body(&[each_choose(creature, &n_of(1)), rest()]),
        body(&[choose(YOU, creature, &n_of(1)), rest()]),
    ] {
        assert!(got.is_err(), "{got:?}");
    }
}

// "Each player chooses an artifact, a creature, ... then sacrifices the rest"
// (CR 608.2d, 101.4): `OneForEach` and a sacrifice of what was not picked lower
// to `Effect::ChooseKinds`.

use gx_front::ir::effect::{ChooseKinds, KindsChooser};

fn kinds_choose(player: &str, objects: &str, count: &str) -> String {
    let c = format!(
        r#"{{"kind":"Effect","args":{{"result":0,"operation":{{"kind":"ChooseObjects","args":{{"player":{player},"objects":{{"kind":"Zone","args":{{"kind":"Permanent","filter":{objects},"scope":{{"Shared":"Battlefield"}}}}}},"count":{count},"constraints":[{{"OneForEach":[{{"kind":"CardType","args":"Artifact"}},{{"kind":"CardType","args":"Creature"}}]}}]}}}}}}}}"#
    );
    format!(
        r#"{{"kind":"ForEachPlayer","args":{{"binding":0,"players":{{"kind":"All"}},"starting_with":null,"in_chosen_direction":false,"body":{{"instructions":[{c}]}}}}}}"#
    )
}

fn sacrifice(objects: &str) -> String {
    act("Sacrifice", &format!(r#"{{"choose":null,"objects":{objects},"players":{{"kind":"All"}}}}"#))
}

const UNPICKED: &str = r#"{"kind":"Unselected","args":0}"#;

fn kinds_one(ins: &[String]) -> ChooseKinds {
    let got = body(ins);
    let Ok(effects) = got else {
        panic!("lowers: {got:?}");
    };
    let [Effect::ChooseKinds(x)] = effects.as_slice() else {
        panic!("one ChooseKinds, got {effects:?}");
    };
    (**x).clone()
}

/// Each player picks among their own; the unpicked candidates are the rest.
#[test]
fn each_player_picks_one_of_each_kind_and_sacrifices_the_rest() {
    let x = kinds_one(&[
        kinds_choose(BOUND, &controlled_by(BOUND), &n_of(2)),
        sacrifice(UNPICKED),
    ]);
    assert_eq!(x.chooser, KindsChooser::EachControls);
    assert_eq!(x.kinds, vec![Filter::Type(CardType::Artifact), Filter::Type(CardType::Creature)]);
    assert_eq!(x.pick, x.rest);
    assert!(!x.up_to);
    assert_eq!(x.act, ChooseActKind::Sacrifice);
}

/// The controller picks for every player, and the rest is a named set that
/// leaves the picks out.
#[test]
fn the_controller_picks_for_each_player_and_the_rest_is_named() {
    let named = format!(
        r#"{{"kind":"Zone","args":{{"kind":"Permanent","filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{NOT_CHOSEN}]}},"scope":{{"Shared":"Battlefield"}}}}}}"#
    );
    let x = kinds_one(&[
        kinds_choose(YOU, &controlled_by(BOUND), &n_of(2)),
        sacrifice(&named),
    ]);
    assert_eq!(x.chooser, KindsChooser::ForEachPlayer);
    assert_eq!(x.rest, creatures());
    assert_eq!(x.pick, ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: Filter::Permanent });
}

/// A count that is not one per kind, or a choice of another set, keeps its refusal.
#[test]
fn other_kind_choices_keep_their_refusal() {
    for got in [
        body(&[kinds_choose(BOUND, &controlled_by(BOUND), &n_of(3)), sacrifice(UNPICKED)]),
        body(&[kinds_choose(BOUND, &controlled_by(YOU), &n_of(2)), sacrifice(UNPICKED)]),
    ] {
        assert!(got.is_err(), "{got:?}");
    }
}

// "Each opponent chooses a creature with the greatest mana value among creatures
// they control. Return those creatures" and "for each opponent, choose a creature
// with the greatest power among creatures that player controls. Destroy those
// creatures" (CR 608.2d, 101.4): `Effect::ChooseEach`.

use gx_front::ir::effect::{ChooseEach, EachChooser, EachSeats};

/// A creature of the loop's player with the greatest `property` among theirs.
fn most_of_theirs(property: &str) -> String {
    let theirs = format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{}]}}"#,
        controlled_by(BOUND)
    );
    let among = format!(
        r#"{{"kind":"Zone","args":{{"kind":"Permanent","filter":{theirs},"scope":{{"Shared":"Battlefield"}}}}}}"#
    );
    let test = format!(
        r#"{{"kind":"Compare","args":{{"comparison":"Equal","value":{{"kind":"Aggregate","args":{{"aggregation":"Maximum","objects":{among},"property":"{property}"}}}}}}}}"#
    );
    format!(
        r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{},{{"kind":"Property","args":{{"property":"{property}","test":{test}}}}}]}}"#,
        controlled_by(BOUND)
    )
}

fn each_opponent(chooser: &str, filter: &str, players: &str) -> String {
    format!(
        r#"{{"kind":"ForEachPlayer","args":{{"binding":0,"players":{players},"starting_with":null,"in_chosen_direction":false,"body":{{"instructions":[{}]}}}}}}"#,
        choose(chooser, filter, &n_of(1))
    )
}

const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

fn each_one(ins: &[String]) -> ChooseEach {
    let got = body(ins);
    let Ok(effects) = got else {
        panic!("lowers: {got:?}");
    };
    let [Effect::ChooseEach(x)] = effects.as_slice() else {
        panic!("one ChooseEach, got {effects:?}");
    };
    (**x).clone()
}

#[test]
fn each_opponent_chooses_among_theirs_and_the_picks_are_acted_on_together() {
    let x = each_one(&[each_opponent(BOUND, &most_of_theirs("ManaValue"), OPPONENTS), destroy()]);
    assert_eq!((x.seats, x.chooser, x.binding), (EachSeats::Opponents, EachChooser::Seat, 0));
    assert_eq!(x.act, ChooseActKind::Destroy);
    // The loop's own control conjunct is out; the one in the maximum stays.
    let text = format!("{:?}", x.set);
    assert_eq!(text.matches("Bound(0)").count(), 1, "{text}");
}

#[test]
fn the_controller_chooses_among_each_opponents() {
    let x = each_one(&[each_opponent(YOU, &most_of_theirs("Power"), OPPONENTS), destroy()]);
    assert_eq!((x.seats, x.chooser), (EachSeats::Opponents, EachChooser::Controller));
}

/// Two picks each are one pick set of `lanes::pick_set`, made by each opponent, and what all of them
/// picked is destroyed together (CR 101.4).
#[test]
fn two_picks_of_each_opponent_are_one_kept_set() {
    let two = each_opponent(BOUND, &creature_of(BOUND), OPPONENTS).replace("\"Constant\",\"args\":1", "\"Constant\",\"args\":2");
    let got = body(&[two, destroy()]).expect("lowers");
    let [Effect::Pick(x), Effect::Destroy(set)] = got.as_slice() else {
        panic!("a pick and what is destroyed, got {got:?}");
    };
    assert_eq!((x.n.clone(), x.each), (Some(Num::Fixed(2)), Some((Seats::Opponents, 0))));
    assert_eq!(set, &ObjSet::Moved(x.keep));
}

/// The controller over every player, another controller's set and a later read of the picks keep
/// their refusal.
#[test]
fn other_each_choices_keep_their_refusal() {
    let all = r#"{"kind":"All"}"#;
    let theirs = creature_of(BOUND);
    for (label, got) in [
        ("controller over all", body(&[each_opponent(YOU, &theirs, all), destroy()])),
        ("a set of the controller's", body(&[each_opponent(BOUND, &creature_of(YOU), OPPONENTS), destroy()])),
        ("a read of the picks", body(&[each_opponent(BOUND, &theirs, OPPONENTS), destroy(), destroy()])),
    ] {
        assert!(got.is_err(), "{label}: {got:?}");
    }
}
