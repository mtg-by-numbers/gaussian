//! "For each creature sacrificed (destroyed) this way" through the census
//! (`lower::judge`, the path the probe and the bench take; CR 608.2c, 400.7j).
//!
//! The release writes the count as `CountObjects` over `Transition { phase:
//! Before, result: r }`, optionally inside a `Matching` filter, where `r` is the
//! `result` id of the moving instruction. It lowers to `ObjSet::Moved(i)`, `i`
//! the moving effect's index in the body; a reference with no moving
//! instruction, a mover that is not a sacrifice or a destroy, and a `Matching`
//! filter the move does not imply each refuse by name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// Each opponent sacrifices a creature; the controller makes a token for each.
const SACRIFICE: &str = r#"{"args":{"operation":{"args":{"choose":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"kind":"Sacrifice"},"result":0},"kind":"Effect"}"#;

/// Destroy every flying creature.
const DESTROY: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"kind":"Flying"},"kind":"HasKeyword"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"regeneration":true},"kind":"Destroy"},"result":0},"kind":"Effect"}"#;

/// "Create a 2/2 token for each creature sacrificed this way": `count`.
fn tokens(count: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"tokens":[{{"amount":{count},"recipe":{{"Defined":{{"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["Black"],"name":"FromSubtypes","power_toughness":[{{"args":2,"kind":"Constant"}},{{"args":2,"kind":"Constant"}}],"subtypes":["Zombie"],"supertypes":[]}}}},"words":"CreatingEffect"}}]}},"kind":"CreateTokens"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// "Put a +1/+1 counter on the source for each creature destroyed this way": `count`.
fn counters(count: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"placements":[{{"amount":{count},"kind":{{"PowerToughness":[1,1]}},"recipients":{{"args":{{"args":{{"kind":"Source"}},"kind":"One"}},"kind":"Objects"}},"selection":null}}]}},"kind":"PutCounters"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// `CountObjects` over `Transition { Before, result }`.
fn transition(result: u32) -> String {
    format!(
        r#"{{"args":{{"args":{{"phase":"Before","result":{result}}},"kind":"Transition"}},"kind":"CountObjects"}}"#
    )
}

/// `CountObjects` over `Matching { filter, Transition { Before, 0 } }`.
fn matching(filter: &str) -> String {
    format!(
        r#"{{"args":{{"args":{{"filter":{filter},"objects":{{"args":{{"phase":"Before","result":0}},"kind":"Transition"}}}},"kind":"Matching"}},"kind":"CountObjects"}}"#
    )
}

/// A sorcery whose spell has `instructions`.
fn sorcery(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}],
"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

/// A creature whose enters trigger has `instructions` (the release's own shape:
/// no intervening if, a zone-change event on the source).
fn creature(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}},"event":{{"ZoneChange":{{"from":null,"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}],
"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":[3,3],"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Sorcery".into(),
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

/// The census verdict of `instructions` as a sorcery, `None` with no release.
fn judge(instructions: &[&str]) -> Option<Result<lower::Lowered, Vec<String>>> {
    judge_card(&sorcery(instructions))
}

/// The census verdict of the card `json`, `None` with no release.
fn judge_card(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("this_way: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

/// The lowered body of the first ability, as text.
fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities[0])
}

/// CR 608.2c, 400.7j: "a token for each creature sacrificed this way" counts
/// the set the sacrifice moved.
#[test]
fn a_sacrifice_count_lowers_to_the_moved_set() {
    let Some(r) = judge(&[SACRIFICE, &tokens(&transition(0))]) else {
        return;
    };
    let l = r.expect("the sacrifice and its token count lower through the census");
    assert!(shown(&l).contains("Moved(0)"), "{}", shown(&l));
}

/// CR 608.2c, 400.7j: "a counter for each creature destroyed this way", the
/// `Matching` creature filter implied by the destroy's own filter.
#[test]
fn a_destroy_count_lowers_through_an_implied_matching() {
    let creature = r#"{"args":"Creature","kind":"CardType"}"#;
    let Some(r) = judge(&[DESTROY, &counters(&matching(creature))]) else {
        return;
    };
    let l = r.expect("the destroy and its counter count lower through the census");
    assert!(shown(&l).contains("Moved(0)"), "{}", shown(&l));
}

/// The move is the second instruction: the index is its effect index, not its
/// result id.
#[test]
fn the_index_is_the_effect_index() {
    let filler = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":7},"kind":"Effect"}"#;
    let moved = SACRIFICE.replace(r#""result":0"#, r#""result":3"#);
    let Some(r) = judge(&[filler, &moved, &tokens(&transition(3))]) else {
        return;
    };
    let l = r.expect("lowers");
    assert!(shown(&l).contains("Moved(1)"), "{}", shown(&l));
}

/// A `Matching` filter the destroy does not imply keeps its refusal.
#[test]
fn a_matching_the_move_does_not_imply_refuses() {
    let zombie = r#"{"args":"Zombie","kind":"Subtype"}"#;
    let Some(r) = judge(&[SACRIFICE, &tokens(&matching(zombie))]) else {
        return;
    };
    let why = r.expect_err("a Zombie filter is not implied by a creature sacrifice");
    assert!(
        why.iter().any(|w| w == "shape:matching this way"),
        "{why:?}"
    );
}

/// CR 608.2h, 111.7: "for each nontoken creature you controlled that was
/// destroyed this way" tests the moved creatures as they last existed: the
/// tests the destroy does not imply lower to `MovedBefore`.
#[test]
fn a_nontoken_count_of_your_destroyed_creatures_lowers_to_moved_before() {
    let f = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Token"},"kind":"Not"}],"kind":"AllOf"}"#;
    let Some(r) = judge(&[DESTROY, &tokens(&matching(f))]) else {
        return;
    };
    let l = r.expect("the destroy and its filtered count lower");
    let s = shown(&l);
    assert!(s.contains("MovedBefore(0, AllOf(["), "{s}");
    assert!(s.contains("Not(Token)"), "{s}");
}

/// CR 608.2h: "the number of nonartifact creatures destroyed this way" tests the
/// card type of each as it last existed.
#[test]
fn a_nonartifact_count_lowers_to_moved_before() {
    let f = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":"Artifact","kind":"CardType"},"kind":"Not"}],"kind":"AllOf"}"#;
    let Some(r) = judge(&[DESTROY, &tokens(&matching(f))]) else {
        return;
    };
    let l = r.expect("the destroy and its filtered count lower");
    let s = shown(&l);
    assert!(s.contains("MovedBefore(0, Not(Type(Artifact)))"), "{s}");
}

/// A reference to a result no earlier instruction made refuses.
#[test]
fn a_reference_to_no_mover_refuses() {
    let Some(r) = judge(&[SACRIFICE, &tokens(&transition(9))]) else {
        return;
    };
    let why = r.expect_err("result 9 is no instruction");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}

/// A mover that is neither a sacrifice nor a destroy refuses.
#[test]
fn a_mover_that_is_not_a_sacrifice_or_destroy_refuses() {
    let gain = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":0},"kind":"Effect"}"#;
    let Some(r) = judge(&[gain, &tokens(&transition(0))]) else {
        return;
    };
    let why = r.expect_err("a life gain moves nothing");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}

/// The release's own trigger shape: "when this enters, destroy all creatures
/// with flying; put a +1/+1 counter on this for each creature destroyed this way".
#[test]
fn the_enters_trigger_lowers() {
    let creature_atom = r#"{"args":"Creature","kind":"CardType"}"#;
    let card = creature(&[DESTROY, &counters(&matching(creature_atom))]);
    let Some(r) = judge_card(&card) else {
        return;
    };
    let l = r.expect("the trigger lowers through the census");
    assert!(shown(&l).contains("Moved(0)"), "{}", shown(&l));
}

/// "You gain life equal to `property` of" `object`.
fn gain_equal(property: &str, object: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{{"args":{{"information":"CurrentOrLastKnown","object":{object},"property":"{property}"}},"kind":"ObjectProperty"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// `Query { index, objects: Transition { Before, result } }`: "that creature".
fn that_one(index: u32, result: u32) -> String {
    format!(
        r#"{{"args":{{"index":{index},"objects":{{"args":{{"phase":"Before","result":{result}}},"kind":"Transition"}}}},"kind":"Query"}}"#
    )
}

/// [`SACRIFICE`] by the ability's controller alone.
fn one_sacrifices() -> String {
    SACRIFICE.replace("OpponentsOf", "One")
}

/// CR 608.2c, 608.2h: "sacrifices a creature. You gain life equal to that
/// creature's toughness" reads the sacrificed creature's toughness as the sum
/// over the one-member set the sacrifice moved.
#[test]
fn that_creatures_toughness_reads_the_moved_set() {
    for (prop, want) in [
        ("Toughness", "Sum(Toughness, Moved(0))"),
        ("Power", "Sum(Power, Moved(0))"),
        ("ManaValue", "Sum(ManaValue, Moved(0))"),
    ] {
        let Some(r) = judge(&[&one_sacrifices(), &gain_equal(prop, &that_one(0, 0))]) else {
            return;
        };
        let l = r.expect("the sacrifice and the property of what it moved lower");
        assert!(shown(&l).contains(want), "{}", shown(&l));
    }
}

/// "That creature" after each opponent sacrificed one: the reading does not say whose it is, and
/// the sum over all of them is no creature's toughness (CR 608.2c).
#[test]
fn that_creature_of_several_players_refuses() {
    let Some(r) = judge(&[SACRIFICE, &gain_equal("Toughness", &that_one(0, 0))]) else {
        return;
    };
    let why = r.expect_err("one of several");
    assert!(
        why.iter().any(|w| w == "shape:this way one of several"),
        "{why:?}"
    );
}

/// A property of a member past the first, or of a reference no earlier
/// instruction moved, keeps the kind's refusal.
#[test]
fn another_query_of_a_moved_set_refuses() {
    for (object, why_has) in [
        (that_one(1, 0), "Expr::ObjectProperty"),
        (that_one(0, 9), "Expr::ObjectProperty"),
    ] {
        let Some(r) = judge(&[&one_sacrifices(), &gain_equal("Toughness", &object)]) else {
            return;
        };
        let why = r.expect_err("not the one moved object");
        assert!(why.iter().any(|w| w.contains(why_has)), "{why:?}");
    }
}

/// A spell with one creature target and `instructions`.
fn targeting(instructions: &[&str]) -> String {
    let target = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;
    sorcery(instructions).replace(r#""targets":[]"#, &format!(r#""targets":[{target}]"#))
}

/// "Exile target creature" (or return it to its owner's hand): effect result 0.
fn move_target(destination: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"destination":{destination},"objects":{{"args":{{"args":{{"index":0,"slot":0}},"kind":"Target"}},"kind":"One"}},"qualifiers":[]}},"kind":"Move"}},"result":0}},"kind":"Effect"}}"#
    )
}

const EXILE: &str = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const BATTLEFIELD: &str = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}}"#;

/// CR 608.2c, 400.7j, 608.2h: "exile target creature; you gain life equal to
/// its power" (and "return target creature to its owner's hand; ... mana
/// value of the card returned this way") read the set the move made.
#[test]
fn a_move_before_read_lowers_to_the_moved_set() {
    for (dest, prop, want) in [
        (EXILE, "Power", "Sum(Power, Moved(0))"),
        (HAND, "ManaValue", "Sum(ManaValue, Moved(0))"),
    ] {
        let card = targeting(&[&move_target(dest), &gain_equal(prop, &that_one(0, 0))]);
        let Some(r) = judge_card(&card) else {
            return;
        };
        let l = r.expect("the move and the property of what it moved lower");
        assert!(shown(&l).contains(want), "{}", shown(&l));
    }
    let card = targeting(&[&move_target(EXILE), &tokens(&transition(0))]);
    if let Some(r) = judge_card(&card) {
        let l = r.expect("the move and the count of what it moved lower");
        assert!(shown(&l).contains("Moved(0)"), "{}", shown(&l));
    }
}

/// A move to the battlefield is a return the copy cannot follow (CR 608.2h):
/// its "this way" read keeps the refusal.
#[test]
fn a_move_to_the_battlefield_stays_refused() {
    let card = targeting(&[&move_target(BATTLEFIELD), &tokens(&transition(0))]);
    let Some(r) = judge_card(&card) else {
        return;
    };
    let why = r.expect_err("a return to the battlefield is not a Before move");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}

/// `CountObjects` over `Transition { After, result }`: "for each card exiled this way".
fn transition_after(result: u32) -> String {
    transition(result).replace("Before", "After")
}

/// CR 608.2c, 400.7j: a count of what a move made, in the "after" phase,
/// reads the same set as the "before" count; a property of the moved object
/// in that phase is the new object's (not the last-known one the set form
/// captures), so it keeps the refusal.
#[test]
fn a_move_after_count_lowers_and_an_after_property_refuses() {
    for dest in [EXILE, HAND] {
        let card = targeting(&[&move_target(dest), &tokens(&transition_after(0))]);
        let Some(r) = judge_card(&card) else {
            return;
        };
        let l = r.expect("the count of what the move made lowers");
        assert!(shown(&l).contains("Moved(0)"), "{}", shown(&l));
    }
    let after = that_one(0, 0).replace("Before", "After");
    let card = targeting(&[&move_target(EXILE), &gain_equal("Power", &after)]);
    let why = judge_card(&card)
        .expect("release")
        .expect_err("an after property refuses");
    assert!(!why.is_empty(), "{why:?}");
    let card = targeting(&[&move_target(BATTLEFIELD), &tokens(&transition_after(0))]);
    let why = judge_card(&card)
        .expect("release")
        .expect_err("a return stays refused");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}

/// "Exile target player's graveyard" (effect result 0).
const GRAVEYARD_EXILE: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}"#;

/// CR 608.2c, 400.7j: "for each creature card exiled this way" over a
/// graveyard exile counts the cards of the moved set that pass the filter.
#[test]
fn a_filtered_move_after_count_lowers_to_moved_where() {
    let count = r#"{"args":{"args":{"filter":{"args":"Creature","kind":"CardType"},"objects":{"args":{"phase":"After","result":0},"kind":"Transition"}},"kind":"Matching"},"kind":"CountObjects"}"#;
    let Some(r) = judge(&[GRAVEYARD_EXILE, &tokens(count)]) else {
        return;
    };
    let l = r.expect("the filtered count of what the move made lowers");
    assert!(shown(&l).contains("MovedWhere(0"), "{}", shown(&l));
}

/// CR 608.2c, 400.7j: the release writes "creature cards exiled this way" over
/// a graveyard exile as `Before`; a card-type test reads the same after the move.
#[test]
fn a_filtered_before_count_over_a_graveyard_exile_lowers_to_moved_where() {
    let count = r#"{"args":{"args":{"filter":{"args":"Creature","kind":"CardType"},"objects":{"args":{"phase":"Before","result":0},"kind":"Transition"}},"kind":"Matching"},"kind":"CountObjects"}"#;
    let Some(r) = judge(&[GRAVEYARD_EXILE, &tokens(count)]) else {
        return;
    };
    let l = r.expect("the filtered count of the cards the exile took lowers");
    assert!(shown(&l).contains("MovedWhere(0"), "{}", shown(&l));
}

/// "Exile all creatures" (effect result 0): a group of the battlefield's creatures.
const EXILE_CREATURES: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}"#;

/// `Aggregate { Sum, property, objects: Transition { phase, result } }`: "their total power".
fn total(property: &str, phase: &str, result: u32) -> String {
    format!(
        r#"{{"args":{{"aggregation":"Sum","objects":{{"args":{{"phase":"{phase}","result":{result}}},"kind":"Transition"}},"property":"{property}"}},"kind":"Aggregate"}}"#
    )
}

/// "You gain life equal to" `amount`.
fn gain_amount(amount: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{amount},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// CR 608.2c, 608.2h: "exile all creatures; you gain life equal to their total
/// power / mana value" sums the property over the group the move made.
#[test]
fn a_group_total_over_a_move_lowers_to_the_moved_sum() {
    for (prop, want) in [
        ("Power", "Sum(Power, Moved(0))"),
        ("ManaValue", "Sum(ManaValue, Moved(0))"),
    ] {
        let Some(r) = judge(&[EXILE_CREATURES, &gain_amount(&total(prop, "Before", 0))]) else {
            return;
        };
        let l = r.expect("the group move and the total of what it moved lower");
        assert!(shown(&l).contains(want), "{}", shown(&l));
    }
}

/// CR 108.2b, 111.6: subtypes alone, with no zone named, are asked of the cards that permanents
/// became, and a token is none. With the zone named the text asks about the permanents.
#[test]
fn subtypes_of_exiled_permanents_with_no_zone_ask_for_cards() {
    let god = r#"{"args":"God","kind":"Subtype"}"#;
    let there = r#"{"args":[{"args":"God","kind":"Subtype"},{"args":{"Shared":"Exile"},"kind":"InZone"}],"kind":"AllOf"}"#;
    for (filter, card) in [(god, true), (there, false)] {
        let count = matching(filter).replace("Before", "After");
        let Some(r) = judge(&[EXILE_CREATURES, &gain_amount(&count)]) else {
            return;
        };
        let l = r.expect("the count of the exiled Gods lowers");
        assert_eq!(shown(&l).contains("Card]"), card, "{}", shown(&l));
    }
}

/// The new object's characteristics (CR 400.7j) are not the last-known ones the
/// set form captures: the "after" total keeps the refusal.
#[test]
fn a_group_total_in_the_after_phase_stays_refused() {
    let Some(r) = judge(&[EXILE_CREATURES, &gain_amount(&total("Power", "After", 0))]) else {
        return;
    };
    let why = r.expect_err("an after-phase property is the new object's");
    assert!(why.iter().any(|w| w == "shape:this way source"), "{why:?}");
}

/// CR 608.2h, 400.7j: inside a per-player loop, counting or summing moved
/// objects by who controlled them as they last existed lowers to `MovedBefore`.
#[test]
fn per_player_moved_before_controller_and_power_lower() {
    let m = r#"{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"objects":{"args":{"phase":"Before","result":0},"kind":"Transition"}},"kind":"Matching"}"#;
    let wrap = |op: &str| format!(r#"{{"args":{{"binding":0,"body":{{"instructions":[{{"args":{{"operation":{op},"result":4294967295}},"kind":"Effect"}}]}},"in_chosen_direction":false,"players":{{"kind":"All"}},"starting_with":null}},"kind":"ForEachPlayer"}}"#);
    let draw = wrap(&format!(r#"{{"args":{{"amount":{{"args":{m},"kind":"CountObjects"}},"players":{{"args":{{"args":0,"kind":"Bound"}},"kind":"One"}}}},"kind":"Draw"}}"#));
    let power = wrap(&format!(r#"{{"args":{{"amount":{{"args":{{"aggregation":"Sum","objects":{m},"property":"Power"}},"kind":"Aggregate"}},"players":{{"args":{{"args":0,"kind":"Bound"}},"kind":"One"}}}},"kind":"GainLife"}}"#));
    for (inst, want) in [(&draw, "MovedBefore(0, Controller(Bound(0)))"), (&power, "Sum(Power, MovedBefore(0, Controller(Bound(0))))")] {
        let Some(r) = judge(&[EXILE_CREATURES, inst]) else { return };
        let l = r.expect("per-player MovedBefore lowers");
        assert!(shown(&l).contains(want), "{}", shown(&l));
    }
}

/// "Destroy all creatures. For each creature destroyed this way, its controller
/// creates a token": the release writes it as a `ForEachPlayer` over a bare
/// `Matching` of the players who controlled one (CR 608.2c, 608.2h, 400.7j).
const EACH_CONTROLLER: &str = r#"{"args":{"binding":0,"body":{"instructions":[{"args":{"operation":{"args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"tokens":[{"amount":{"args":{"args":{"filter":{"args":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"kind":"ControlledBy"},"objects":{"args":{"phase":"Before","result":0},"kind":"Transition"}},"kind":"Matching"},"kind":"CountObjects"},"recipe":{"Defined":{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"}],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["White"],"name":"FromSubtypes","power_toughness":[{"args":1,"kind":"Constant"},{"args":1,"kind":"Constant"}],"subtypes":["Spirit"],"supertypes":[]}},"words":"CreatingEffect"}]},"kind":"CreateTokens"},"result":4294967295},"kind":"Effect"}]},"in_chosen_direction":false,"players":{"args":{"binding":0,"condition":{"args":{"left":{"args":{"args":{"filter":{"args":{"args":{"args":0,"kind":"Bound"},"kind":"One"},"kind":"ControlledBy"},"objects":{"args":{"phase":"Before","result":0},"kind":"Transition"}},"kind":"Matching"},"kind":"CountObjects"},"test":{"args":{"comparison":"Greater","value":{"args":0,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"}},"kind":"Matching"},"starting_with":null},"kind":"ForEachPlayer"}"#;

/// Destroy all creatures.
const DESTROY_ALL: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"regeneration":false},"kind":"Destroy"},"result":0},"kind":"Effect"}"#;

/// CR 608.2c: a loop over "its controller" lowers to every seat under an `If` of
/// that seat's own count, the body reading the same last-known count.
#[test]
fn a_loop_over_the_controllers_of_what_a_move_moved_lowers() {
    let Some(r) = judge(&[DESTROY_ALL, EACH_CONTROLLER]) else { return };
    let l = r.expect("the controllers' loop lowers");
    let s = shown(&l);
    assert!(s.contains("ForEachPlayer"), "{s}");
    assert!(s.contains("MovedBefore(0, Controller(Bound(0)))"), "{s}");
}

/// Its owner may put a target on top of their library; "if they do" one thing, "if they don't" the bottom.
const ON_TOP_OR_NOT: &str = r#"{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":{"args":"Land","kind":"CardType"},"kind":"Not"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"action":{"args":{"destination":{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Top"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"players":{"args":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"OwnerOf"},"kind":"One"}},"kind":"EachPlayer"},"result":0},"kind":"Effect"}]},"decider":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"OwnerOf"}},"kind":"Optional"},{"args":{"condition":{"args":{"end":"Top","result":0},"kind":"MovedToOwnersLibrary"},"otherwise":{"instructions":[{"args":{"operation":{"args":{"action":{"args":{"destination":{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Bottom"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"players":{"args":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"OwnerOf"},"kind":"One"}},"kind":"EachPlayer"},"result":4294967294},"kind":"Effect"}]},"then":{"instructions":[{"args":{"operation":{"args":{"additional":[],"amount":{"args":2,"kind":"Constant"},"preventable":true,"recipients":{"args":{"args":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"OwnerOf"},"kind":"One"},"kind":"Players"},"rider":null,"source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]}},"kind":"Spell"}"#;

/// CR 608.2c, 400.7j: "if they do" counts what the move put into a library, and "if they don't" also moves on
/// what went to another zone instead.
#[test]
fn if_they_put_it_on_top_counts_what_got_there() {
    use gx_ir::effect::{Destination, Effect};
    use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
    let v = json::parse(ON_TOP_OR_NOT.as_bytes()).expect("sample JSON parses");
    let gx_ir::ability::Ability::Spell(x) = lower::ability::ability(&v).expect("lowers") else {
        panic!("a spell");
    };
    let e = x.effects;
    let it = || ObjSet::One(ObjRef::Target(0));
    let [Effect::MayBy(_, may), Effect::If { cond, otherwise, .. }] = &e[..] else {
        panic!("{e:?}");
    };
    assert_eq!(may[..], [Effect::Move(it(), Destination::LibraryTop)]);
    let there = ObjSet::MovedWhere(0, Box::new(Filter::Zone(Zone::Library)));
    assert!(format!("{cond:?}").contains(&format!("Count({there:?}), Gt, Fixed(0)")), "{cond:?}");
    let bottom = |s| Effect::Move(s, Destination::LibraryBottom);
    assert_eq!(otherwise[..], [bottom(it()), bottom(ObjSet::Moved(0))]);
}

/// CR 608.2c: a reference the rewrite can't resolve (who performed an instruction that no one
/// performs, here) is refused. It used to be lowered again from the same tree, for ever.
#[test]
fn a_reference_the_rewrite_cannot_resolve_refuses() {
    let a = json::parse(
        r#"{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"choice":{"OnePerColor":{"PowerToughness":[1,1]}},"objects":{"args":{"filter":{"args":[{"args":"Dragon","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"kind":"PutChosenCounters"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":{"left":{"args":{"args":0,"kind":"Affected","effect":0,"earlier":"all"},"kind":"CountObjects"},"test":{"args":{"comparison":"Equal","value":{"args":5,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"action":"WinGame","actor":{"args":{"args":{"index":0,"phase":"Before","result":0},"kind":"Result"},"kind":"One"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]},"event":{"Turn":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"point":"UpkeepBegins"}},"intervening_if":null,"limits":{"per_turn":null,"total":null},"resolution_exception":null},"kind":"Triggered"}"#
        .as_bytes(),
    )
    .expect("json");
    assert_eq!(
        lower::ability::ability(&a).err(),
        Some("shape:this way source".into())
    );
}
