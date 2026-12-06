//! The Hideaway land's whole face through the census (`lower::judge`, the path
//! the probe and the bench take): `Hideaway 4`, enters tapped, `{T}: Add {G}`
//! and `{G},{T}: you may play the exiled card without paying its mana cost if
//! creatures you control have total power 10 or greater` (CR 702.75a, 607.2a,
//! 118.9). `lower::lower` skips the census, so only this path sees the
//! `CardPlayAction::Either` and `ObjectFilter::ExiledWith` kinds. The shape is
//! the release's own JSON; any other `Either` still refuses.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const HIDDEN_CARD: &str = r#"{
    "action": "Either",
    "actor": {"args": {"kind": "AbilityController"}, "kind": "One"},
    "cards": {"args": {"args": {"index": 0, "objects": {"args": {
        "filter": {"args": {"kind": "Source"}, "kind": "ExiledWith"},
        "kind": "Card", "scope": {"Shared": "Exile"}}, "kind": "Zone"}},
        "kind": "Query"}, "kind": "One"},
    "count": {"Exactly": {"args": 1, "kind": "Constant"}},
    "group": null,
    "terms": {"cast_filter": null, "condition": null, "cost": "Free", "during": null, "effects": [], "face_down": null, "flash": false, "into_exile": false, "limit": null, "may_look": false, "spend_as": null, "then": null}
}"#;

/// The land's four abilities; `operation` is the activated ability's one effect.
fn land(operation: &str) -> String {
    format!(
        r#"{{"abilities":[
{{"args":{{"ability":{{"args":{{"amount":{{"args":4,"kind":"Constant"}},"cost":null,"filter":null,"mechanic":"Hideaway"}},"kind":"Mechanic"}},"label":null,"reminder":true}},"kind":"WithPresentation"}},
{{"args":{{"active":"SourceEntering","body":{{"instructions":[{{"args":{{"operation":{{"args":{{"change":{{"SetTapped":true}}}},"kind":"ModifyEvent"}},"result":4294967295}},"kind":"Effect"}}]}},"event":{{"Enter":{{"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}}}},"kind":"Replacement"}},
{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"mana":{{"Amount":{{"amount":{{"args":1,"kind":"Constant"}},"color":"Green"}}}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"restriction":null}},"kind":"AddMana"}},"result":4294967295}},"kind":"Effect"}}]}},"cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}},"kind":"Activated"}},
{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"condition":{{"args":{{"left":{{"args":{{"aggregation":"Sum","objects":{{"args":{{"filter":{{"args":[{{"args":"Creature","kind":"CardType"}},{{"args":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"kind":"ControlledBy"}}],"kind":"AllOf"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},"property":"Power"}},"kind":"Aggregate"}},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":10,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{{"args":{{"body":{{"instructions":[{{"args":{{"operation":{operation},"result":4294967295}},"kind":"Effect"}}]}},"decider":{{"kind":"AbilityController"}}}},"kind":"Optional"}}]}}}},"kind":"If"}}]}},"cost":{{"parts":[{{"Mana":[{{"Color":"Green"}}]}},"TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}},"kind":"Activated"}}],
"characteristics":{{"card_types":["Land"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#
    )
}

fn play(args: &str) -> String {
    format!(r#"{{"args":{args},"kind":"PlayCards"}}"#)
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Hideaway Land".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the land with `operation`, or `None` with no release.
fn judge(operation: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("hideaway_census: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(&land(operation))))
}

/// CR 702.75a, 607.2a, 118.9: the whole land judges, and its play lowers to
/// `PlayHidden`.
#[test]
fn the_hideaway_land_judges() {
    let Some(r) = judge(&play(HIDDEN_CARD)) else {
        return;
    };
    let l = r.expect("the Hideaway land lowers through the census");
    let shown = format!("{:?}", l.card.abilities[3]);
    assert!(shown.contains("PlayHidden"), "{shown}");
}

/// Into exile, two cards, and an `ExiledWith` outside a `PlayCards` each still
/// refuse.
#[test]
fn other_either_shapes_still_refuse() {
    let into_exile = HIDDEN_CARD.replace(r#""into_exile": false"#, r#""into_exile": true"#);
    let two = HIDDEN_CARD.replace(
        r#""args": 1, "kind": "Constant""#,
        r#""args": 2, "kind": "Constant""#,
    );
    let moved = r#"{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"args":{"filter":{"args":{"kind":"Source"},"kind":"ExiledWith"},"kind":"Card","scope":{"Shared":"Exile"}},"kind":"Zone"},"qualifiers":[]},"kind":"Move"}"#;
    for op in [play(&into_exile), play(&two), moved.to_owned()] {
        let Some(r) = judge(&op) else {
            return;
        };
        assert!(r.is_err(), "{op}");
    }
}
