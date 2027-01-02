//! "The object a move made" through the census (`lower::judge`, the path the
//! probe and the bench take; CR 400.7, 400.7e, 603.10a, 608.2c).
//!
//! The release names the card a move left by `Result { phase: After, result: r }`
//! (`r` the `result` id of the moving instruction, `index` 0 its one object) and
//! the Aura a host's leaving left by `AuraAfterEnchantedLeft`. The first lowers
//! to `ObjRef::TargetBecame(i)`, `i` the target the move named; the second to
//! `ObjRef::SourceBecame`. A reference with no such mover, a move to a hidden
//! zone, a move of anything but one target, and an Aura read for another host
//! each refuse by name. "Third from the top" lowers to
//! `Destination::LibraryFromTop(3)` (CR 401.7).
//!
//! The four cards below are the release's own JSON, without their names.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "{G}: exile target card from a graveyard. If it was a creature card, put a
/// +1/+1 counter on this and gain 1 life."
const EXILE_THEN_READ: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":{"filter":{"args":"Creature","kind":"CardType"},"object":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}},"kind":"ObjectMatches"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"placements":[{"amount":{"args":1,"kind":"Constant"},"kind":{"PowerToughness":[1,1]},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"},{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967294},"kind":"Effect"}]}},"kind":"If"}]},"cost":{"parts":[{"Mana":[{"Color":"Green"}]}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"Green"}],"power_toughness":[2,2],"subtypes":["Ooze"],"supertypes":[]}}"#;

/// "Return target creature card from your graveyard to the battlefield. If it's
/// an Angel, put two +1/+1 counters on it."
const RETURN_THEN_COUNT: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":{"filter":{"args":"Angel","kind":"Subtype"},"object":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}},"kind":"ObjectMatches"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"placements":[{"amount":{"args":2,"kind":"Constant"},"kind":{"PowerToughness":[1,1]},"recipients":{"args":{"args":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"},"kind":"One"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]}},"kind":"Spell"}],"characteristics":{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"White"},{"Color":"White"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// "Enchant creature ... When enchanted creature dies, return this to its
/// owner's hand."
const AURA: &str = r#"{"abilities":[{"args":{"hosts":{"Permanents":{"args":"Creature","kind":"CardType"}}},"kind":"Enchant"},{"args":{"affected":{"Objects":{"args":{"args":{"kind":"Source"},"kind":"AttachedTo"},"kind":"One"}},"changes":[{"args":{"power":{"args":4,"kind":"Constant"},"toughness":{"args":4,"kind":"Constant"}},"kind":"Pump"},{"args":{"kind":"Flying"},"kind":"GrantKeyword"},{"args":{"kind":"FirstStrike"},"kind":"GrantKeyword"},{"args":{"Add":["Angel"]},"kind":"Subtypes"}],"kind":"Ordinary"},"kind":"Static"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"args":{"aura":{"kind":"Source"},"host":{"kind":"EventSubject"}},"kind":"AuraAfterEnchantedLeft"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":"Battlefield","objects":{"args":{"args":{"kind":"Source"},"kind":"AttachedTo"},"kind":"SameObject"},"to":"Graveyard"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"White"},{"Color":"White"}],"power_toughness":null,"subtypes":["Aura"],"supertypes":[]}}"#;

/// 183891b0: menace; when this enters, sacrifice any number of other
/// permanents, then draw that many; "when this dies or is put into exile from
/// the battlefield, you may put it into its owner's library third from the
/// top".
const LEAVES_TO_LIBRARY: &str = r#"{"abilities":[{"args":{"kind":"Menace"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"choose":"AnyNumber","objects":{"args":{"filter":{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Sacrifice"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"amount":{"args":{"args":{"phase":"Before","result":0},"kind":"Transition"},"kind":"CountObjects"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":{"FromTop":{"args":3,"kind":"Constant"}}}},"objects":{"args":{"kind":"EventDestination"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]},"event":{"AnyOf":[{"ZoneChange":{"from":"Battlefield","objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Exile"}},{"ZoneChange":{"from":"Battlefield","objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Graveyard"}}]},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Black"},{"Color":"Black"}],"power_toughness":[5,6],"subtypes":["Zombie","God"],"supertypes":["Legendary"]}}"#;

/// "At the beginning of your upkeep, reveal the top card of your library. If it's
/// a creature card, put it onto the battlefield. That creature gains haste until
/// end of turn. Sacrifice it at the beginning of the next end step."
const REVEAL_THEN_PUT: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"count":{"args":1,"kind":"Constant"},"from":"Top","objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}},"kind":"Take"}},"kind":"Reveal"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":{"left":{"args":{"args":{"filter":{"args":"Creature","kind":"CardType"},"objects":{"args":0,"kind":"Observed"}},"kind":"Matching"},"kind":"CountObjects"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":0,"kind":"Observed"},"qualifiers":[]},"kind":"Move"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"args":{"index":0,"phase":"After","result":1},"kind":"Result"},"kind":"One"}},"changes":[{"args":{"kind":"Haste"},"kind":"GrantKeyword"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"},{"args":{"operation":{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"choose":null,"objects":{"args":{"args":{"index":0,"phase":"After","result":1},"kind":"Result"},"kind":"One"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Sacrifice"},"result":4294967294},"kind":"Effect"}]},"event":{"Turn":{"players":{"kind":"All"},"point":"EndStepBegins"}},"expires":null,"intervening_if":null,"start":"Immediately"},"kind":"CreateDelayedTrigger"},"result":4294967293},"kind":"Effect"}]}},"kind":"If"}]},"event":{"Turn":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"point":"UpkeepBegins"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Red"},{"Color":"Green"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// add60aad: "You may put it onto the battlefield. If you don't, put it into your hand." without the
/// "if you don't", as the data has it.
const PUT_OR_HAND: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"},{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967294},"kind":"Effect"}]}},"kind":"Spell"}],"characteristics":{"card_types":["Instant"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"Green"},{"Color":"White"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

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

/// The census verdict of the card `json`, `None` with no release.
fn judge(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("after_move: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

/// The lowered abilities, as text.
fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities)
}

/// `card` with its one `from` text replaced by `to`.
fn edited(card: &str, from: &str, to: &str) -> String {
    assert_eq!(card.matches(from).count(), 1, "{from} is in the card once");
    card.replace(from, to)
}

/// The refusals of `card`, `None` with no release.
fn refused(card: &str) -> Option<Vec<String>> {
    judge(card).map(|r| r.expect_err("the card refuses"))
}

/// CR 400.7, 608.2h: "if it was a creature card" reads the exiled card, the
/// object the exile made; the counter and the life gain stay on the source.
#[test]
fn an_exiled_card_is_read_after_the_move() {
    let Some(r) = judge(EXILE_THEN_READ) else {
        return;
    };
    let l = r.expect("the exile and its read lower through the census");
    let s = shown(&l);
    assert!(s.contains("Is(TargetBecame(0), Type(Creature))"), "{s}");
    assert!(s.contains("AddCounters { on: One(Source)"), "{s}");
}

/// CR 400.7, 603.6: "if it's an Angel, put two counters on it" reads and acts on
/// the permanent the return made.
#[test]
fn a_returned_permanent_is_read_and_given_counters() {
    let Some(r) = judge(RETURN_THEN_COUNT) else {
        return;
    };
    let l = r.expect("the return and its read lower through the census");
    let s = shown(&l);
    assert!(s.contains("Is(TargetBecame(0), Subtype(\"Angel\"))"), "{s}");
    assert!(s.contains("AddCounters { on: One(TargetBecame(0))"), "{s}");
}

/// CR 400.7, 608.2c: the source returned to the battlefield, then read ("if it's
/// an Angel, put two counters on it"), is the object that arrived, not the card
/// that left.
#[test]
fn a_returned_source_is_read_as_the_object_that_arrived() {
    let card = edited(
        RETURN_THEN_COUNT,
        r#""objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers""#,
        r#""objects":{"args":{"kind":"Source"},"kind":"One"},"qualifiers""#,
    );
    let Some(r) = judge(&card) else { return };
    let l = r.expect("the return of the source and its read lower");
    let s = shown(&l);
    assert!(s.contains("Is(Returned(0), Subtype(\"Angel\"))"), "{s}");
    assert!(s.contains("AddCounters { on: One(Returned(0))"), "{s}");
}

/// CR 400.7, 603.10a, 704.5m: "return this to its owner's hand" after the
/// enchanted creature died moves the card the Aura became.
#[test]
fn an_aura_after_its_host_left_is_the_source_became() {
    let Some(r) = judge(AURA) else {
        return;
    };
    let l = r.expect("the Aura's trigger lowers through the census");
    let s = shown(&l);
    assert!(s.contains("Move(One(SourceBecame), Hand)"), "{s}");
}

/// "When this dies, exile it": the release names the card the source became by
/// the query for the one object its event made in a graveyard; `to` is the
/// zone the event moves the source to and `zone` the zone the query reads.
fn dies_and_exiles(to: &str, zone: &str) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"destination":{{"Exile":{{"arrival":{{"counters":[],"states":[]}},"visibility":"FaceUp"}}}},"objects":{{"args":{{"args":{{"index":0,"objects":{{"args":{{"objects":{{"args":{{"kind":"EventDestination"}},"kind":"One"}},"zone":"{zone}"}},"kind":"InZone"}}}},"kind":"Query"}},"kind":"One"}},"qualifiers":[]}},"kind":"Move"}},"result":0}},"kind":"Effect"}}]}},"event":{{"ZoneChange":{{"from":"Battlefield","objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"to":"{to}"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}],
"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":[1,1],"subtypes":[],"supertypes":[]}}}}"#
    )
}

/// CR 400.7e, 603.6: in a trigger of the source's own death, "the card this
/// became in the graveyard" is the card the source became.
#[test]
fn the_card_a_dying_source_became_is_the_source_became() {
    let Some(r) = judge(&dies_and_exiles("Graveyard", "Graveyard")) else {
        return;
    };
    let l = r.expect("the dying trigger's exile lowers through the census");
    let s = shown(&l);
    assert!(s.contains("Move(One(SourceBecame), Exile)"), "{s}");
}

/// CR 400.7, 608.2c: of another zone than the event's the card is asked whether it is there.
#[test]
fn an_event_destination_elsewhere_is_asked_where_it_is() {
    for (to, zone) in [("Exile", "Graveyard"), ("Graveyard", "Exile")] {
        let Some(read) = judge(&dies_and_exiles(to, zone)) else {
            return;
        };
        let s = shown(&read.expect("the card lowers"));
        let asked = format!("If {{ cond: Is(SourceBecame, Zone({zone}))");
        assert!(s.contains(&asked), "{to} {zone}: {s}");
    }
}

/// A result no earlier instruction made refuses.
#[test]
fn a_result_no_instruction_made_refuses() {
    let card = edited(
        EXILE_THEN_READ,
        r#""index":0,"phase":"After","result":0"#,
        r#""index":0,"phase":"After","result":9"#,
    );
    let Some(why) = refused(&card) else { return };
    assert!(why.iter().any(|w| w == "shape:result after"), "{why:?}");
}

/// Only the move's first object is a result a later instruction can read.
#[test]
fn a_later_object_of_the_result_refuses() {
    let card = edited(
        EXILE_THEN_READ,
        r#""index":0,"phase":"After","result":0"#,
        r#""index":1,"phase":"After","result":0"#,
    );
    let Some(why) = refused(&card) else { return };
    assert!(why.iter().any(|w| w == "shape:result after"), "{why:?}");
}

/// A card moved into a library is no object a later read can find (a hand
/// keeps the card's characteristics, a library hides it).
#[test]
fn a_move_to_a_hidden_zone_refuses() {
    let library = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":{"FromTop":{"args":3,"kind":"Constant"}}}}"#;
    let exile = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
    let card = edited(EXILE_THEN_READ, exile, library);
    let Some(why) = refused(&card) else { return };
    assert!(why.iter().any(|w| w == "shape:result after"), "{why:?}");
}

/// Nor is a number of it read, and nothing is done to it (CR 400.7, 400.7j).
#[test]
fn a_card_moved_to_a_library_is_neither_measured_nor_acted_on() {
    let library = r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":{"FromTop":{"args":3,"kind":"Constant"}}}}"#;
    let exile = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
    let it = r#"{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}"#;
    // The condition asks about the source, so the one read of the card is the one put in below.
    let asked = edited(EXILE_THEN_READ, it, r#"{"kind":"Source"}"#);
    let number = format!(
        r#""amount":{{"args":{{"information":"CurrentOrLastKnown","object":{it},"property":"ManaValue"}},"kind":"ObjectProperty"}},"players""#
    );
    let measured = edited(&asked, r#""amount":{"args":1,"kind":"Constant"},"players""#, &number);
    let acted = edited(
        &asked,
        r#""recipients":{"args":{"args":{"kind":"Source"},"kind":"One"}"#,
        &format!(r#""recipients":{{"args":{{"args":{it},"kind":"One"}}"#),
    );
    for card in [measured, acted] {
        // The same read of an exiled card lowers: only the zone makes it refuse.
        let Some(open) = judge(&card) else { return };
        open.expect("a read of the exiled card lowers");
        let hidden = judge(&edited(&card, exile, library)).expect("the release is there");
        assert!(hidden.is_err(), "a card in a library was read: {}", shown(&hidden.expect("lowered")));
    }
}

/// A move of a set of objects, not of one target, has no one object to read.
#[test]
fn a_move_of_a_set_refuses() {
    let one = r#""objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let all = r#""objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Shared":"Graveyard"}},"kind":"Zone"}"#;
    let card = edited(EXILE_THEN_READ, one, all);
    let Some(why) = refused(&card) else { return };
    assert!(why.iter().any(|w| w == "shape:result after"), "{why:?}");
}

/// An Aura read for a host other than the trigger's event subject refuses.
#[test]
fn an_aura_read_for_another_host_refuses() {
    let card = edited(
        AURA,
        r#""host":{"kind":"EventSubject"}"#,
        r#""host":{"kind":"Source"}"#,
    );
    let Some(why) = refused(&card) else { return };
    assert!(why.iter().any(|w| w == "shape:aura after"), "{why:?}");
}

/// "Third from the top" (183891b0's own text).
const THIRD: &str = r#""position":{"FromTop":{"args":3,"kind":"Constant"}}"#;

/// CR 400.7e, 603.2c, 603.6, 603.10a: "when this dies or is put into exile"
/// is two triggers, one per zone the source leaves to; each half's "her" is
/// the card the source became there. With "on top" for "third from the top",
/// the face lowers.
#[test]
fn the_card_a_source_dying_or_exiled_became_is_the_source_became() {
    let card = edited(LEAVES_TO_LIBRARY, THIRD, r#""position":"Top""#);
    let Some(r) = judge(&card) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let s = shown(&l);
    let moves = s.matches("Move(One(SourceBecame), LibraryTop)").count();
    assert_eq!(moves, 2, "{s}");
    for zone in ["Exile", "Graveyard"] {
        let ev = format!("to: {zone}, objects: SameObject(Source)");
        assert!(s.contains(&ev), "{zone}: {s}");
    }
}

/// CR 400.7e, 401.7: the real face lowers whole: each half puts the card the
/// source became into its owner's library third from the top.
#[test]
fn the_real_face_lowers_third_from_the_top() {
    let Some(r) = judge(LEAVES_TO_LIBRARY) else {
        return;
    };
    let l = r.expect("the real face lowers through the census");
    let s = shown(&l);
    let moves = s
        .matches("Move(One(SourceBecame), LibraryFromTop(3))")
        .count();
    assert_eq!(moves, 2, "{s}");
}

/// A position with no `MOVE` code (first from the top, past 128) keeps the
/// shared refusal by name.
#[test]
fn a_library_position_outside_two_to_128_refuses() {
    for n in [1, 129] {
        let to = format!(r#""position":{{"FromTop":{{"args":{n},"kind":"Constant"}}}}"#);
        let Some(why) = refused(&edited(LEAVES_TO_LIBRARY, THIRD, &to)) else {
            return;
        };
        assert_eq!(why, ["shape:library position"], "{n}");
    }
}

/// CR 400.7: a source moved to its owner's hand leaves no object the trigger
/// can find, so that half keeps its refusal.
#[test]
fn the_card_a_source_returned_to_hand_became_stays_refused() {
    let card = edited(LEAVES_TO_LIBRARY, r#""to":"Exile""#, r#""to":"Hand""#);
    let Some(why) = refused(&card) else { return };
    assert!(
        why.iter().any(|w| w == "ObjectRef::EventDestination"),
        "{why:?}"
    );
}

/// "When this enters, you may exile target creature with toughness 3 or more
/// until this leaves": the exile and its return share one `Optional` body.
const MAY_EXILE_UNTIL: &str = r#"{"abilities":[{"args":{"ability":{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"property":"Toughness","test":{"args":{"comparison":"GreaterOrEqual","value":{"args":3,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"duration":{"WhileOnBattlefield":{"kind":"Source"}},"objects":{"args":{"phase":"After","result":0},"kind":"Transition"}},"kind":"ReturnAfter"},"result":4294967295},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"White"}],"power_toughness":null,"subtypes":[],"supertypes":[]},"name":"Suspension Field","schema_version":240}"#;

/// CR 610.3a, 608.2d: the return names the exile made inside the same "may"; the
/// exile's effect index is the "may"'s own.
#[test]
fn an_exile_and_its_return_inside_one_may_lower() {
    let Some(r) = judge(MAY_EXILE_UNTIL) else {
        return;
    };
    let l = r.expect("the optional exile until this leaves lowers");
    let s = shown(&l);
    assert!(s.contains("May([Move(One(Target(0)), Exile), ReturnAfter { objects: Moved(0), until: Leaves(SameObject(Source)) }])"), "{s}");
}

/// A return naming a result no exile of its body made keeps the refusal.
#[test]
fn a_return_of_no_exile_in_the_may_refuses() {
    let card = edited(MAY_EXILE_UNTIL, r#""phase":"After","result":0"#, r#""phase":"After","result":7"#);
    if let Some(e) = refused(&card) {
        assert_eq!(e, vec!["shape:this way source".to_string()]);
    }
}

/// "When this enters, you may sacrifice a token. When you do, exile target
/// creature an opponent controls until this leaves": the exile and its return
/// sit in a reflexive trigger's own body.
const REFLEXIVE_EXILE_UNTIL: &str = r#"{"abilities":[{"args":{"kind":"Vigilance"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"choose":{"AsManyAsCan":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"kind":"Token"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Sacrifice"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"duration":{"WhileOnBattlefield":{"kind":"Source"}},"objects":{"args":{"phase":"After","result":1},"kind":"Transition"}},"kind":"ReturnAfter"},"result":4294967295},"kind":"Effect"}]},"condition":null,"performed":0},"kind":"ReflexiveTrigger"},"result":4294967294},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"White"}],"power_toughness":[2,2],"subtypes":["Halfling","Soldier"],"supertypes":[]}}"#;

/// CR 603.12, 610.3a, 608.2d: the return names the exile made first in the
/// reflexive trigger's own body, whose effects are numbered from 0.
#[test]
fn an_exile_and_its_return_inside_a_reflexive_trigger_lower() {
    let Some(r) = judge(REFLEXIVE_EXILE_UNTIL) else {
        return;
    };
    let l = r.expect("the reflexive exile until this leaves lowers");
    let s = shown(&l);
    assert!(s.contains("ReturnAfter { objects: Moved(0), until: Leaves(SameObject(Source)) }"), "{s}");
}

/// A return naming a result no exile of the reflexive body made keeps the refusal.
#[test]
fn a_return_of_no_exile_in_the_reflexive_body_refuses() {
    let card = edited(REFLEXIVE_EXILE_UNTIL, r#""phase":"After","result":1"#, r#""phase":"After","result":7"#);
    if let Some(e) = refused(&card) {
        assert_eq!(e, vec!["shape:this way source".to_string()]);
    }
}

/// "Exile target creature you control, then return that card to the battlefield
/// under its owner's control. It gains first strike until end of turn."
const BLINK: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":"Owner"}},"objects":{"args":{"objects":{"args":{"phase":"After","result":0},"kind":"Transition"},"zone":"Exile"},"kind":"InZone"},"qualifiers":[]},"kind":"Move"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"phase":"After","result":1},"kind":"Transition"}},"changes":[{"args":{"kind":"FirstStrike"},"kind":"GrantKeyword"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"}]}},"kind":"Spell"}],"characteristics":{"card_types":["Instant"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"White"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// CR 400.7, 406.1, 611.2c: "it" is the card the return put onto the battlefield;
/// the return itself reads the card the exile left in exile.
#[test]
fn a_blink_gives_its_keyword_to_the_card_it_returned() {
    let Some(r) = judge(BLINK) else {
        return;
    };
    let l = r.expect("the exile, the return and the keyword lower");
    let s = shown(&l);
    assert!(s.contains("from: Set(MovedWhere(0, Zone(Exile)))"), "{s}");
    assert!(s.contains("on: Objects(Created(1))"), "{s}");
}

/// A keyword read of a return whose cards no exile made keeps the refusal.
#[test]
fn a_return_of_no_exile_refuses() {
    let card = edited(BLINK, r#""phase":"After","result":0"#, r#""phase":"After","result":9"#);
    if let Some(e) = refused(&card) {
        assert_eq!(e, vec!["ObjectSet::InZone".to_string()]);
    }
}

/// Flash; "whenever a creature deals combat damage to you, if this entered this
/// turn, exile that creature until this leaves the battlefield".
const INTERVENING_EXILE: &str = r#"{"abilities":[{"args":{"args":{"keyword":{"kind":"Flash"},"reminder":true},"kind":"WithReminder"},"kind":"Keyword"},{"args":{"ability":{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"kind":"EventSubject"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"duration":{"WhileOnBattlefield":{"kind":"Source"}},"objects":{"args":{"phase":"After","result":0},"kind":"Transition"}},"kind":"ReturnAfter"},"result":4294967295},"kind":"Effect"}]},"event":{"Damage":{"grouping":"SourceRecipient","kind":"Combat","recipients":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}},"source_kind":"Permanent","sources":{"args":"Creature","kind":"CardType"},"subject":"Source"}},"intervening_if":{"args":{"filter":{"args":{"args":{"left":{"args":{"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Candidate"},"kind":"SameObject"},"to":"Battlefield"}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"kind":"Condition"},"object":{"kind":"Source"}},"kind":"ObjectMatches"},"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"White"},{"Color":"White"}],"power_toughness":[4,4],"subtypes":["Human","Soldier"],"supertypes":["Legendary"]}}"#;

/// CR 603.4, 610.3a: the intervening "if" is the body's first effect, so the
/// exile the return reads is effect 1.
#[test]
fn an_exile_under_an_intervening_if_and_its_return_lower() {
    let Some(r) = judge(INTERVENING_EXILE) else {
        return;
    };
    let l = r.expect("the exile and its return lower under the intervening if");
    let s = shown(&l);
    assert!(s.contains("ReturnAfter { objects: Moved(1), until: Leaves(SameObject(Source)) }"), "{s}");
}

/// A return naming a result no exile of the body made keeps the refusal.
#[test]
fn a_return_of_no_exile_under_an_intervening_if_refuses() {
    let card = edited(INTERVENING_EXILE, r#""phase":"After","result":0"#, r#""phase":"After","result":7"#);
    if let Some(e) = refused(&card) {
        assert_eq!(e, vec!["shape:this way source".to_string()]);
    }
}

/// "When this enters, you may return target Equipment card from your graveyard
/// to the battlefield. If you do, you may attach it to this creature" (the
/// move is the payment's own action).
const PAID_RETURN: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Equipment","kind":"Subtype"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"cost":{"parts":[{"PlayerAction":{"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}]},"player":{"kind":"AbilityController"}}}]},"optional":true,"player":{"kind":"AbilityController"}},"kind":"PayCost"},"result":1},"kind":"Effect"},{"args":{"condition":{"args":1,"kind":"PaymentChosen"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"attachments":{"args":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"},"kind":"One"},"host":{"kind":"Source"}},"kind":"Attach"},"result":4294967295},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]}},"kind":"If"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":5},{"Color":"White"}],"power_toughness":[4,6],"subtypes":["Human","Soldier"],"supertypes":[]},"name":"Auriok Survivors","schema_version":240}"#;

/// CR 608.2c, 400.7: what the payment's own move made is read in the `If` of
/// that payment, as the object target 0 became.
#[test]
fn a_move_made_by_a_payment_is_read_where_the_payment_was_made() {
    let Some(r) = judge(PAID_RETURN) else {
        return;
    };
    let s = shown(&r.expect("the paid return and the attach lower"));
    assert!(s.contains("TargetBecame(0)"), "{s}");
}

/// A read outside an `If` of that payment finds no object a declined payment
/// made, so the card keeps its refusal (the shared lowering's).
#[test]
fn a_move_made_by_a_payment_is_not_read_without_the_payment() {
    let card = edited(PAID_RETURN, r#""args":1,"kind":"PaymentChosen""#, r#""args":7,"kind":"PaymentChosen""#);
    if let Some(e) = refused(&card) {
        assert_eq!(e, vec!["CostPart::PlayerAction".to_string()]);
    }
}

/// 17da3654: "Whenever this creature enters or attacks, you may exile target card from a
/// graveyard. If a creature card is exiled this way, you gain 2 life. If a
/// noncreature card is exiled this way, this creature gets +1/+1 until end of
/// turn."
const OPTIONAL_THEN_READ: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"},{"args":{"condition":{"args":{"filter":{"args":"Creature","kind":"CardType"},"object":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}},"kind":"ObjectMatches"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":2,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"},{"args":{"condition":{"args":{"filter":{"args":{"args":"Creature","kind":"CardType"},"kind":"Not"},"object":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}},"kind":"ObjectMatches"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"power":{"args":1,"kind":"Constant"},"toughness":{"args":1,"kind":"Constant"}},"kind":"Pump"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967294},"kind":"Effect"}]}},"kind":"If"}]},"event":{"AnyOf":[{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}},{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}}]},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"Green"}],"power_toughness":[3,2],"subtypes":["Dinosaur"],"supertypes":[]}}"#;

/// 27a91ebd: a sorcery with gift a card: "Return target creature card from your
/// graveyard to the battlefield. Then if the gift was promised and that creature
/// isn't legendary, create a token that's a copy of that creature, except it's 1/1."
const GIFT_THEN_READ: &str = r#"{"abilities":[{"args":{"ability":{"args":{"gift":[{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"GiftedPlayer"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]}],"promised":{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":{"filter":{"args":{"args":"Legendary","kind":"Supertype"},"kind":"Not"},"object":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}},"kind":"ObjectMatches"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"tokens":[{"amount":{"args":1,"kind":"Constant"},"recipe":{"Copy":{"exceptions":[{"args":{"power":{"args":1,"kind":"Constant"},"toughness":{"args":1,"kind":"Constant"}},"kind":"SetPowerToughness"}],"object":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}}},"words":"CreatingEffect"}]},"kind":"CreateTokens"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]}},"kind":"Spell"},"unpromised":{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]}},"kind":"Spell"}},"kind":"Gift"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Black"},{"Color":"Black"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// 9f90dcd1: "When this creature enters, return target creature card from your graveyard
/// to your hand. If that card is a Goblin card, this creature gains haste until
/// end of turn."
const HAND_THEN_READ: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":{"filter":{"args":"Goblin","kind":"Subtype"},"object":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"}},"kind":"ObjectMatches"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"kind":"Haste"},"kind":"GrantKeyword"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Black"}],"power_toughness":[3,3],"subtypes":["Goblin","Rogue"],"supertypes":[]}}"#;

/// CR 608.2c: a card returned from a graveyard to a hand, read after the move,
/// is read as the target itself (its characteristics are the same in a hand).
#[test]
fn a_card_returned_to_a_hand_is_read_after_the_move_as_the_target() {
    let Some(r) = judge(HAND_THEN_READ) else {
        return;
    };
    let s = shown(&r.expect("the return and the read lower"));
    assert!(s.contains("Target(0)"), "{s}");
}

/// CR 608.2c: the `If`s that read what an optional move made are lowered inside
/// the optional body, where a declined move leaves nothing to read.
#[test]
fn an_if_after_an_optional_move_is_folded_into_the_optional_body() {
    let Some(r) = judge(OPTIONAL_THEN_READ) else {
        return;
    };
    let s = shown(&r.expect("the optional exile and both reads lower"));
    assert!(s.contains("TargetBecame(0)"), "{s}");
    assert!(s.contains("May([Move"), "{s}");
}

/// An `If` with an `otherwise` is not folded (a declined body would run it), so
/// the read keeps its refusal.
#[test]
fn an_if_with_an_otherwise_after_an_optional_move_is_not_folded() {
    let card = OPTIONAL_THEN_READ.replacen(
        r#""otherwise":{"instructions":[]}"#,
        r#""otherwise":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967290},"kind":"Effect"}]}"#,
        1,
    );
    if let Some(e) = refused(&card) {
        assert_eq!(e, vec!["shape:result after".to_string()]);
    }
}

/// CR 702.174a, 608.2c: the promised branch of a gift reads the object its own
/// move made.
#[test]
fn a_gift_branch_reads_the_object_its_own_move_made() {
    let Some(r) = judge(GIFT_THEN_READ) else {
        return;
    };
    let s = shown(&r.expect("the gift and its branch lower"));
    assert!(s.contains("TargetBecame(0)"), "{s}");
}

/// A read of a result no move of the branch made keeps its refusal.
#[test]
fn a_gift_branch_read_of_no_move_refuses() {
    let card = GIFT_THEN_READ.replace(r#""phase":"After","result":0"#, r#""phase":"After","result":7"#);
    if let Some(e) = refused(&card) {
        assert_eq!(e, vec!["shape:result after".to_string()]);
    }
}

/// CR 701.47a, 702.172a, 608.2c: the Army an amass chose, and the creature a
/// spree mode's choice made, are read by a later instruction as the body's
/// pick (`ObjRef::Picked(0)`). Oracle ids of four such cards of the release.
#[test]
fn an_amassed_army_and_a_spree_pick_are_read_as_the_picked_object() {
    let Some(dir) = ogram::default_dir() else {
        println!("after_move: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let ids = [
        "3a06f4c1-2af1-495f-914f-1ac4e26f87d4",
        "65c5e120-7a3d-475f-9bb2-8ddb5062e4ba",
        "eda99a16-6a7c-4f39-8a6b-a284e6afd3fc",
        "7e7ec3d6-a84f-4cc3-93f4-4d181d41e126",
    ];
    let mut seen = 0;
    rel.faces(|f, _| {
        if ids.contains(&f.oracle_id.as_str()) {
            let l = lower::judge(&schema, f).expect("the card lowers");
            assert!(shown(&l).contains("Picked(0)"), "{}: {}", f.oracle_id, shown(&l));
            seen += 1;
        }
    })
    .expect("the faces decode");
    assert_eq!(seen, ids.len());
}

/// CR 701.20a, 400.7, 603.7c, 608.2c: the creature a revealed card's put made gains
/// haste and is the one the delayed trigger sacrifices.
#[test]
fn a_revealed_card_put_onto_the_battlefield_is_read_as_the_object_that_arrived() {
    let Some(r) = judge(REVEAL_THEN_PUT) else { return };
    let l = r.expect("the reveal, the put and both reads lower");
    let s = shown(&l);
    assert!(s.contains("on: Objects(One(Returned(0)))"), "{s}");
    assert!(s.contains("hold: Some(One(Returned(0)))"), "{s}");
}

/// A delayed trigger that reads a result no instruction made keeps its refusal.
#[test]
fn a_read_of_a_move_that_was_not_the_put_refuses() {
    let card = edited(
        REVEAL_THEN_PUT,
        r#""index":0,"phase":"After","result":1},"kind":"Result"},"kind":"One"},"players""#,
        r#""index":0,"phase":"After","result":7},"kind":"Result"},"kind":"One"},"players""#,
    );
    let Some(r) = refused(&card) else { return };
    assert!(r.iter().any(|x| x.contains("delayed return")), "{r:?}");
}

/// CR 608.2c, 608.2d: a card that a player may put onto the battlefield is not taken off it again
/// whatever they chose. The data lost an "if you don't", so the card refuses by name.
#[test]
fn a_move_after_a_choice_to_put_refuses() {
    let Some(why) = refused(PUT_OR_HAND) else {
        return;
    };
    assert_eq!(why, ["shape:move after a choice to put"]);
}

/// CR 400.7, 608.2c: the same card with its "if you don't", "the card if it is still in the
/// graveyard": the move to the hand is under that condition.
#[test]
fn a_move_of_a_target_still_in_the_graveyard_is_conditional() {
    let target = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
    let hand = r#""destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":"#;
    let still = format!(r#"{{"args":{{"objects":{target},"zone":"Graveyard"}},"kind":"InZone"}}"#);
    let card = edited(PUT_OR_HAND, &format!("{hand}{target}"), &format!("{hand}{still}"));
    let Some(r) = judge(&card) else { return };
    let s = shown(&r.expect("the choice and the conditional move lower"));
    let (may, zone) = (s.find("May").expect("the choice"), s.rfind("Zone(Graveyard)"));
    assert!(zone.is_some_and(|z| z > may), "{s}");
}
