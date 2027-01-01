//! The page-counter artifact's whole face through the census (`lower::judge`,
//! the path the probe and the bench take): enters with a page counter, a
//! commander enters-or-attacks trigger that puts one on the source, and
//! `{1},{T}, Remove a page counter from this artifact: Draw a card` (CR 122.1,
//! 118.3, 602.2b). `lower::lower` skips the census, so only this path sees the
//! `CounterAmount::Count` kind. The shape is the release's own JSON.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const PLAYER: &str = r#"{"kind":"AbilityController"}"#;
const AMOUNT: &str = r#"{"Count":{"Exactly":{"args":1,"kind":"Constant"}}}"#;
const RECIPIENTS: &str = r#"{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}"#;

/// The artifact with the removal's `player`, `amount` and `recipients`.
fn artifact(player: &str, amount: &str, recipients: &str) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"active":"SourceEntering","body":{{"instructions":[{{"args":{{"operation":{{"args":{{"change":{{"AddCounters":{{"amount":{{"args":1,"kind":"Constant"}},"kind":{{"Named":"PageCounter"}}}}}}}},"kind":"ModifyEvent"}},"result":4294967295}},"kind":"Effect"}}]}},"event":{{"Enter":{{"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}}}},"kind":"Replacement"}},
{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"placements":[{{"amount":{{"args":1,"kind":"Constant"}},"kind":{{"Named":"PageCounter"}},"recipients":{{"args":{{"args":{{"kind":"Source"}},"kind":"One"}},"kind":"Objects"}},"selection":null}}]}},"kind":"PutCounters"}},"result":4294967295}},"kind":"Effect"}}]}},"event":{{"AnyOf":[{{"Object":{{"event":"Attacks","objects":{{"args":[{{"args":"Commander","kind":"State"}},{{"args":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"kind":"OwnedBy"}}],"kind":"AllOf"}}}}}},{{"ZoneChange":{{"from":null,"objects":{{"args":[{{"args":"Commander","kind":"State"}},{{"args":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"kind":"OwnedBy"}}],"kind":"AllOf"}},"to":"Battlefield"}}}}]}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}},
{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{{"args":{{"operation":{{"args":{{"amount":{{"args":1,"kind":"Constant"}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}},"kind":"Draw"}},"result":4294967295}},"kind":"Effect"}}]}},"cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}},"TapSymbol",{{"RemoveCounters":{{"removals":[{{"amount":{amount},"kind":{{"Named":"PageCounter"}},"player":{player},"recipients":{recipients},"selection":null}}]}}}}]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}},"kind":"Activated"}}],
"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":["Book"],"supertypes":[]}}}}"#
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Page Artifact".into(),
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

/// The census verdict of the artifact, or `None` with no release.
fn judge(
    player: &str,
    amount: &str,
    recipients: &str,
) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("page_cost_census: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(
        &schema,
        &face_rec(&artifact(player, amount, recipients)),
    ))
}

/// CR 122.1, 118.3, 602.2b: the whole artifact judges, the removal a cost part.
#[test]
fn the_page_artifact_judges() {
    let Some(r) = judge(PLAYER, AMOUNT, RECIPIENTS) else {
        return;
    };
    let l = r.expect("the page artifact lowers through the census");
    let shown = format!("{:?}", l.card.abilities);
    assert!(shown.contains("RemoveCounters"), "{shown}");
}

/// CR 601.2b, 602.2b: "one or more" counters are a number announced, at least one.
#[test]
fn one_or_more_counters_are_an_announced_number() {
    let amount = r#"{"Count":{"AtLeast":{"args":1,"kind":"Constant"}}}"#;
    let Some(r) = judge(PLAYER, amount, RECIPIENTS) else {
        return;
    };
    let shown = format!("{:?}", r.expect("it lowers").card.abilities);
    assert!(shown.contains("Announced { many: Least(1)"), "{shown}");
}

/// Another seat, zero, and a removal from a target each refuse.
#[test]
fn other_removals_still_refuse() {
    let target = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"Objects"}"#;
    let cases = [
        (r#"{"kind":"Opponent"}"#, AMOUNT, RECIPIENTS),
        (
            PLAYER,
            r#"{"Count":{"Exactly":{"args":0,"kind":"Constant"}}}"#,
            RECIPIENTS,
        ),
        (PLAYER, AMOUNT, target),
    ];
    for (p, a, r) in cases {
        let Some(v) = judge(p, a, r) else {
            return;
        };
        assert!(v.is_err(), "{p} {a} {r}");
    }
}
