//! Reveal until a card passes a filter, the revealed rest to the graveyard, and
//! discover (`gx_front::lower::lanes::m1p_reveal`; CR 701.20a, 701.57a, 118.9).
//!
//! The three release cards below are the release's own JSON, without their
//! names, cited by Oracle id prefix. The other samples are hand-written JSON.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Whenever you cast a spell, each opponent reveals cards from the top of their library until they reveal a land card, then puts those cards into their graveyard." Oracle id prefix `9b55fb72`.
const EACH_OPPONENT_REVEALS: &str = r#"{"abilities":[{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"power":{"args":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"zone":"Graveyard"}}},"kind":"Zone"},"kind":"CountObjects"},"toughness":{"args":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"zone":"Graveyard"}}},"kind":"Zone"},"kind":"CountObjects"}},"kind":"SetBasePowerToughness"}],"kind":{"CharacteristicDefining":{"contributes_to_color_identity":true,"keyword":null}}},"kind":"Static"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"binding":0,"body":{"instructions":[{"args":{"operation":{"args":{"at_most":null,"count":{"args":1,"kind":"Constant"},"filter":{"args":"Land","kind":"CardType"},"library":{"args":0,"kind":"Bound"}},"kind":"RevealUntil"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"destination":{"OwnersGraveyard":{"counters":[],"states":[]}},"objects":{"args":{"objects":{"args":0,"kind":"Observed"},"zone":"Library"},"kind":"InZone"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]},"in_chosen_direction":false,"players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"starting_with":null},"kind":"ForEachPlayer"}]},"event":{"Spell":{"event":"Cast","players":{"args":{"kind":"AbilityController"},"kind":"One"},"spells":{"kind":"Any"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"Blue"},{"Color":"Black"}],"power_toughness":[0,0],"subtypes":["Horror"],"supertypes":[]}}"#;

/// Exile cards from the top until a nonland card; cast it free if its mana value is at most 8, else to hand; every revealed card stays in exile. Oracle id prefix `5370ee80`.
const EXILES_UNTIL_NONLAND: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"actor":{"kind":"AbilityController"},"library":{"kind":"AbilityController"},"stop":{"Matching":{"count":{"args":1,"kind":"Constant"},"filter":{"args":{"args":"Land","kind":"CardType"},"kind":"Not"}}}},"kind":"ExileLibraryUntil"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"cost":{"parts":[{"PlayerAction":{"body":{"instructions":[{"args":{"operation":{"args":{"action":"CastSpell","actor":{"args":{"kind":"AbilityController"},"kind":"One"},"cards":{"args":{"filter":{"args":{"property":"ManaValue","test":{"args":{"comparison":"LessOrEqual","value":{"args":8,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"},"objects":{"args":0,"kind":"ExileUntilMatches"}},"kind":"Matching"},"count":{"Exactly":{"args":1,"kind":"Constant"}},"group":null,"terms":{"cast_filter":null,"condition":null,"cost":"Free","during":null,"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":null,"may_look":false,"spend_as":null,"then":null}},"kind":"PlayCards"},"result":4294967295},"kind":"Effect"}]},"player":{"kind":"AbilityController"}}}]},"optional":true,"player":{"kind":"AbilityController"}},"kind":"PayCost"},"result":1},"kind":"Effect"},{"args":{"condition":{"args":{"args":1,"kind":"PaymentChosen"},"kind":"Not"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"objects":{"args":0,"kind":"ExileUntilMatches"},"zone":"Exile"},"kind":"InZone"},"qualifiers":[]},"kind":"Move"},"result":4294967294},"kind":"Effect"}]}},"kind":"If"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"kind":"Source"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967295},"kind":"Effect"}]},"event":{"Player":{"event":"EntersUnderControl","objects":{"args":[{"args":"Dragon","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"players":{"kind":"All"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Red"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// "Discover 10", then Treasures for the difference. Oracle id prefix `a49900b3`.
const DISCOVER_THEN_TREASURES: &str = r#"{"abilities":[{"args":{"ability":{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"action":{"Discover":{"amount":{"args":10,"kind":"Constant"}}},"actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":true},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"tokens":[{"amount":{"args":[{"args":10,"kind":"Constant"},{"args":{"aggregation":"Sum","objects":{"args":0,"kind":"Recorded"},"property":"ManaValue"},"kind":"Aggregate"}],"kind":"Subtract"},"recipe":{"Defined":{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"mana":{"ChooseOne":[{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"White"}},{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Blue"}},{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Black"}},{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Red"}},{"Amount":{"amount":{"args":1,"kind":"Constant"},"color":"Green"}}]},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"restriction":null},"kind":"AddMana"},"result":4294967295},"kind":"Effect"}]},"cost":{"parts":["TapSymbol",{"Sacrifice":{"choose":null,"objects":{"args":{"kind":"Source"},"kind":"One"}}}]},"limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false},"origin":"Ordinary"},"kind":"Activated"}],"abilities_of":null,"card_types":["Artifact"],"chosen_color":false,"chosen_creature_type":false,"colors":[],"name":"FromSubtypes","power_toughness":null,"subtypes":["Treasure"],"supertypes":[]}},"words":"Rules"}]},"kind":"CreateTokens"},"result":4294967295},"kind":"Effect"}]}},"kind":"Spell"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Red"},{"Color":"Red"},{"Color":"Red"}],"power_toughness":null,"subtypes":[],"supertypes":[]}}"#;

/// A sorcery that discovers for `amount` by `actor` (both release JSON).
fn discover_spell(amount: &str, actor: &str) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"action":{{"Discover":{{"amount":{amount}}}}},"actor":{actor}}},"kind":"Keyword"}},"result":0}},"kind":"Effect"}}]}}}},"kind":"Spell"}}],"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}}],"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

const FIVE: &str = r#"{"args":5,"kind":"Constant"}"#;
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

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
        println!("reveal_until_rest: SKIP: {}", ogram::ABSENT);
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

/// CR 701.20a: "each opponent reveals cards from the top of their library
/// until they reveal a land card, then puts those cards into their graveyard"
/// is one reveal-until per opponent, every revealed card (the land too) to the
/// graveyard.
#[test]
fn each_opponent_reveals_until_a_land_the_cards_to_the_graveyard() {
    let Some(r) = judge(EACH_OPPONENT_REVEALS) else {
        return;
    };
    let l = r.expect("the chain lowers through the census");
    let s = shown(&l);
    assert!(s.contains("ForEachPlayer"), "{s}");
    assert!(
        s.contains("RevealUntilRest { player: Bound(0), filter: Type(Land)"),
        "{s}"
    );
    assert!(
        s.contains("to: Zone(Graveyard), rest: Graveyard, cast_free: None, into: 0"),
        "{s}"
    );
}

/// CR 701.57a: "discover N" reveals until a nonland card with mana value N or
/// less; it is cast free or put into hand, the rest on the bottom at random.
#[test]
fn discover_lowers_to_a_reveal_until_with_a_free_cast() {
    let Some(r) = judge(&discover_spell(FIVE, YOU)) else {
        return;
    };
    let l = r.expect("discover lowers through the census");
    let s = shown(&l);
    assert!(
        s.contains(
            "RevealUntilRest { player: You, filter: AllOf([Not(Type(Land)), Compare(ManaValue, Le, Fixed(5))]), to: Zone(Hand), rest: Bottom, cast_free: Some(Fixed(5)), into: 0 }"
        ),
        "{s}"
    );
}

/// Discover by anyone but you, or by a number that is not a constant of 0 or
/// more, refuses by name (CR 701.57a).
#[test]
fn discover_of_another_actor_or_amount_refuses() {
    let Some(r) = judge(&discover_spell(FIVE, r#"{"kind":"All"}"#)) else {
        return;
    };
    assert_eq!(r.expect_err("another actor"), ["shape:discover actor"]);
    let negative = r#"{"args":-1,"kind":"Constant"}"#;
    let r = judge(&discover_spell(negative, YOU)).expect("release");
    assert_eq!(r.expect_err("negative amount"), ["shape:discover amount"]);
}

/// CR 701.57a, 107.1b, 608.2h: a computed number (the toughness of the
/// creature of the event, a target's mana value) is one value, given to the
/// search's filter and to the free cast alike.
#[test]
fn discover_of_a_computed_number_gives_it_to_the_filter_and_the_cast() {
    let toughness = r#"{"args":{"aggregation":"Sum","objects":{"args":{"kind":"Source"},"kind":"One"},"property":"Toughness"},"kind":"Aggregate"}"#;
    let Some(r) = judge(&discover_spell(toughness, YOU)) else {
        return;
    };
    let s = shown(&r.expect("a computed number lowers"));
    let n = "Expr(Sum(Toughness, One(Source)))";
    assert!(
        s.contains(&format!("Compare(ManaValue, Le, {n})")) && s.contains(&format!("cast_free: Some({n})")),
        "{s}"
    );
}

/// CR 701.57a, 608.2h: "discover 10, then Treasures for the difference": the
/// discover's result read later is the found card (`ObjSet::Found(0)`), its
/// mana value subtracted from 10.
#[test]
fn discover_then_a_read_of_the_found_card_lowers() {
    let Some(r) = judge(DISCOVER_THEN_TREASURES) else {
        return;
    };
    let s = shown(&r.expect("the found card's read lowers"));
    assert!(s.contains("cast_free: Some(Fixed(10)), into: 0"), "{s}");
    assert!(
        s.contains("Sub(Fixed(10), Expr(Sum(ManaValue, Found(0))))"),
        "{s}"
    );
}

/// A recorded set that is no discover's result keeps its refusal.
#[test]
fn a_recorded_set_of_another_result_still_refuses() {
    let other = edited(
        DISCOVER_THEN_TREASURES,
        r#""objects":{"args":0,"kind":"Recorded"}"#,
        r#""objects":{"args":1,"kind":"Recorded"}"#,
    );
    let Some(r) = judge(&other) else {
        return;
    };
    let why = r.expect_err("another result refuses");
    assert!(why.iter().any(|k| k == "ObjectSet::Recorded"), "{why:?}");
}

/// CR 701.20a, 118.9: every revealed card is exiled and stays there; the
/// nonland card found is cast free when its mana value is 8 or less, else put
/// into the hand.
#[test]
fn a_reveal_until_into_exile_lowers() {
    let Some(r) = judge(EXILES_UNTIL_NONLAND) else {
        return;
    };
    let s = shown(&r.expect("the exile chain lowers"));
    assert!(
        s.contains(
            "ExileUntil { player: You, stop: Found(Not(Type(Land))), found: Some(128), rest: None }"
        ),
        "{s}"
    );
}

/// The found card may go wherever any kept set goes; an exile until two cards are found is
/// another search and refuses by its count.
#[test]
fn an_exile_until_puts_its_card_anywhere_and_finds_one() {
    let two = edited(
        EXILES_UNTIL_NONLAND,
        r#""stop":{"Matching":{"count":{"args":1"#,
        r#""stop":{"Matching":{"count":{"args":2"#,
    );
    let Some(r) = judge(&two) else {
        return;
    };
    let why = r.expect_err("two cards refuse");
    assert!(why.iter().any(|k| k == "shape:exile until count"), "{why:?}");
    let grave = edited(
        EXILES_UNTIL_NONLAND,
        r#"{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"objects""#,
        r#"{"OwnersGraveyard":{"counters":[],"states":[]}},"objects":{"args":{"objects""#,
    );
    let Some(r) = judge(&grave) else {
        return;
    };
    let s = shown(&r.expect("the graveyard is a place like the hand"));
    assert!(s.contains("Move(Moved(128), Graveyard)"), "{s}");
}

/// A reveal-until of two cards, or whose cards go to the hand, is no chain of
/// this lane: it refuses by its kinds.
#[test]
fn another_arrangement_of_the_chain_refuses() {
    let two = edited(
        EACH_OPPONENT_REVEALS,
        r#""count":{"args":1,"kind":"Constant"}"#,
        r#""count":{"args":2,"kind":"Constant"}"#,
    );
    let Some(r) = judge(&two) else {
        return;
    };
    let why = r.expect_err("two cards refuse");
    assert!(why.iter().any(|k| k == "Operation::RevealUntil"), "{why:?}");
    let hand = edited(
        EACH_OPPONENT_REVEALS,
        r#"{"OwnersGraveyard":{"counters":[],"states":[]}}"#,
        r#"{"OwnersHand":{"counters":[],"states":[]}}"#,
    );
    let why = judge(&hand).expect("release").expect_err("hand refuses");
    assert!(why.iter().any(|k| k == "Operation::RevealUntil"), "{why:?}");
}

/// `card` with its one `from` text replaced by `to`.
fn edited(card: &str, from: &str, to: &str) -> String {
    assert_eq!(card.matches(from).count(), 1, "{from} is in the card once");
    card.replace(from, to)
}
