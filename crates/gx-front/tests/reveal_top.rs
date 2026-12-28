//! "Reveal the top card of your library", then act on it by what it is
//! (`lower::judge`; CR 701.20a, 608.2c, 608.2h): `Library::RevealTops`, and its
//! readers `ObjSet::Moved(i)` and `ObjSet::MovedWhere(i, filter)`, `i` the
//! reveal's effect index. An `Observed` that names no such reveal keeps its refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const LIB: &str = r#"{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Library"}}},"kind":"Zone"}"#;
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

fn take(n: u32) -> String {
    format!(
        r#"{{"args":{{"count":{{"args":{n},"kind":"Constant"}},"from":"Top","objects":{LIB}}},"kind":"Take"}}"#
    )
}

fn effect(op: &str) -> String {
    format!(r#"{{"args":{{"operation":{op},"result":4294967295}},"kind":"Effect"}}"#)
}

/// "Reveal the top card of your library" (result 0), `n` cards.
fn reveal(n: u32) -> String {
    let op = format!(r#"{{"args":{{"objects":{}}},"kind":"Reveal"}}"#, take(n));
    effect(&op).replace("4294967295", "0")
}

fn mv(objects: &str, dest: &str) -> String {
    effect(&format!(
        r#"{{"args":{{"destination":{{"{dest}":{{"counters":[],"states":[]}}}},"objects":{objects},"qualifiers":[]}},"kind":"Move"}}"#
    ))
}

fn observed(r: u32) -> String {
    format!(r#"{{"args":{r},"kind":"Observed"}}"#)
}

/// "If it is a land card, put it into your hand."
fn if_land(r: u32) -> String {
    let then = mv(&observed(r), "OwnersHand");
    format!(
        r#"{{"args":{{"condition":{{"args":{{"left":{{"args":{{"args":{{"filter":{{"args":"Land","kind":"CardType"}},"objects":{}}},"kind":"Matching"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":1,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{then}]}}}},"kind":"If"}}"#,
        observed(r)
    )
}

/// "You lose life equal to its mana value."
fn lose_its_mana_value() -> String {
    effect(&format!(
        r#"{{"args":{{"amount":{{"args":{{"information":"CurrentOrLastKnown","object":{{"args":{{"index":0,"objects":{}}},"kind":"Query"}},"property":"ManaValue"}},"kind":"ObjectProperty"}},"players":{YOU}}},"kind":"LoseLife"}}"#,
        observed(0)
    ))
}

/// The census verdict of `instructions` as a sorcery, `None` with no release.
fn judge(instructions: &[String]) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("reveal_top: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let card = format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}],
"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    );
    let rec = FaceRec {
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
    };
    Some(lower::judge(&schema, &rec))
}

fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities[0])
}

/// CR 701.20a, 608.2c: the type test reads the revealed card, then it moves.
#[test]
fn a_type_test_then_a_move() {
    let Some(r) = judge(&[reveal(1), if_land(0)]) else {
        return;
    };
    let s = shown(&r.expect("the reveal and its readers lower"));
    assert!(s.contains("RevealTops") && s.contains("MovedWhere(0,") && s.contains("Moved(0)"), "{s}");
}

/// CR 608.2h, 202.3: the number is the card's mana value; the move of the top card
/// right after the reveal is of the card revealed (CR 701.20b).
#[test]
fn a_mana_value_reads_the_revealed_card() {
    let top = mv(&take(1), "OwnersHand");
    let Some(r) = judge(&[reveal(1), top, lose_its_mana_value()]) else {
        return;
    };
    let s = shown(&r.expect("lowers"));
    assert!(s.contains("Sum(ManaValue, Moved(0))"), "{s}");
}

const CAP: &str = r#"{"args":{"property":"ManaValue","test":{"args":{"comparison":"LessOrEqual","value":{"args":{"objects":{"args":{"filter":{"args":[{"args":"Land","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"property":"Names"},"kind":"CountDistinct"}},"kind":"Compare"}},"kind":"Property"}"#;

/// "You may cast it free": `cap` the spell's mana value cap, `None` for the plain cast.
fn cast(cap: Option<&str>) -> String {
    let (count, filter) = match cap {
        Some(f) => (r#"{"UpTo":{"args":1,"kind":"Constant"}}"#, f),
        None => (r#"{"Exactly":{"args":1,"kind":"Constant"}}"#, "null"),
    };
    effect(&format!(
        r#"{{"args":{{"action":"CastSpell","actor":{YOU},"cards":{{"args":{{"objects":{},"zone":"Library"}},"kind":"InZone"}},"count":{count},"group":null,"terms":{{"cast_filter":{filter},"condition":null,"cost":"Free","during":null,"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":null,"may_look":false,"spend_as":null,"then":null}}}},"kind":"PlayCards"}}"#,
        observed(0)
    ))
}

/// "You may put it onto the battlefield tapped": a pick of up to one land, then its move.
fn pick_land() -> [String; 2] {
    let dest = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":true},"controller":{"Player":{"kind":"AbilityController"}}}}"#;
    let choose = effect(&format!(
        r#"{{"args":{{"constraints":[{{"CanMoveTo":{{"destination":{dest}}}}}],"count":{{"UpTo":{{"args":1,"kind":"Constant"}}}},"objects":{{"args":{{"filter":{{"args":"Land","kind":"CardType"}},"objects":{{"args":{{"objects":{},"zone":"Library"}},"kind":"InZone"}}}},"kind":"Matching"}},"player":{{"kind":"AbilityController"}}}},"kind":"ChooseObjects"}}"#,
        observed(0)
    ))
    .replace("4294967295", "1");
    let put = effect(&format!(
        r#"{{"args":{{"destination":{dest},"objects":{{"args":1,"kind":"Selected"}},"qualifiers":[]}},"kind":"Move"}}"#
    ));
    [choose, put]
}

/// "If it is still on top of your library, draw a card."
fn if_on_top_draw() -> String {
    let draw = effect(&format!(r#"{{"args":{{"amount":{{"args":1,"kind":"Constant"}},"players":{YOU}}},"kind":"Draw"}}"#));
    format!(
        r#"{{"args":{{"condition":{{"args":{{"left":{{"args":{{"args":{{"filter":{{"args":{},"kind":"InSet"}},"objects":{}}},"kind":"Matching"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":1,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{draw}]}}}},"kind":"If"}}"#,
        take(1),
        observed(0)
    )
}

/// CR 118.9, 202.3, 608.2g, 400.7: the cast within a cap, the land put on the battlefield,
/// and the draw only if the card is still on top.
#[test]
fn a_capped_cast_a_land_put_and_the_draw_if_still_on_top() {
    let [choose, put] = pick_land();
    let Some(r) = judge(&[reveal(1), cast(Some(CAP)), choose, put, if_on_top_draw()]) else {
        return;
    };
    let s = shown(&r.expect("the cast, the pick and the test lower"));
    assert!(s.contains("PlayCards") && s.contains("MovedWhere(0, Compare(ManaValue, Le,"), "{s}");
    assert!(s.contains("MovedWhere(0, Zone(Library))") && s.contains("Draw"), "{s}");
}

/// The cast with no cap is the plain one of the revealed card, in a "you may".
#[test]
fn a_plain_cast_of_the_revealed_card() {
    let Some(r) = judge(&[reveal(1), cast(None)]) else {
        return;
    };
    let s = shown(&r.expect("lowers"));
    assert!(s.contains("PlayCards") && s.contains("Moved(0)"), "{s}");
}
