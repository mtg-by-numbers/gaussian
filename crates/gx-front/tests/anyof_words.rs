//! An "A or B" trigger keeps the words its body has under one event
//! (`lower::anyof`; CR 603.2c, 608.2b, 400.7): "up to one target" and the
//! card an earlier instruction moved lower in each alternative, not only
//! under a single event.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "When this enters or dies, return up to one target creature card from your
/// graveyard to the battlefield. Put a +1/+1 counter on it." `EVENT` stands
/// for the trigger's event.
const CARD: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"UpTo":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}},"kind":"InZone"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"destination":{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},"controller":{"Player":{"kind":"AbilityController"}}}},"objects":{"args":TARGET,"kind":TKIND},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"placements":[{"amount":{"args":1,"kind":"Constant"},"kind":{"PowerToughness":[1,1]},"recipients":{"args":{"args":{"args":{"index":0,"phase":"After","result":0},"kind":"Result"},"kind":"One"},"kind":"Objects"},"selection":null}]},"kind":"PutCounters"},"result":4294967295},"kind":"Effect"}]},"event":EVENT,"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2}],"power_toughness":[1,1],"subtypes":[],"supertypes":[]}}"#;

const ENTERS: &str = r#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}}"#;
const DIES: &str = r#"{"ZoneChange":{"from":"Battlefield","objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Graveyard"}}"#;
/// The one-object forms of the target the move names.
const ONE: &str = r#"{"args":{"index":0,"slot":0},"kind":"Target"}"#;

fn card(event: &str, objects: (&str, &str)) -> String {
    CARD.replace("EVENT", event)
        .replace("TARGET", objects.0)
        .replace("TKIND", objects.1)
}

fn any_of() -> String {
    format!(r#"{{"AnyOf":[{ENTERS},{DIES}]}}"#)
}

/// The census verdict of `card`, `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("anyof_words: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let rec = FaceRec {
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
    };
    Some(lower::judge(&schema, &rec))
}

fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities)
}

/// The same body under one event lowers (the baseline the alternatives meet).
#[test]
fn one_event_keeps_up_to_and_the_moved_card() {
    let Some(r) = judge(&card(ENTERS, (ONE, "\"One\""))) else {
        return;
    };
    let s = shown(&r.expect("one event lowers"));
    assert!(s.contains("TargetBecame(0)"), "{s}");
}

/// CR 603.2c: each alternative of "enters or dies" lowers the one body, with
/// the up-to target and the card the move made.
#[test]
fn each_alternative_keeps_up_to_and_the_moved_card() {
    let Some(r) = judge(&card(&any_of(), (ONE, "\"One\""))) else {
        return;
    };
    let l = r.expect("both alternatives lower");
    let s = shown(&l);
    assert_eq!(s.matches("TargetBecame(0)").count(), 2, "{s}");
    assert_eq!(s.matches("UpTo").count(), 2, "{s}");
}

/// The word `Targets(0)` of an "up to one" spec is one target too.
#[test]
fn the_word_of_one_up_to_target_names_the_moved_card() {
    let word = (r#"0"#, "\"Targets\"");
    let Some(r) = judge(&card(&any_of(), word)) else {
        return;
    };
    let s = shown(&r.expect("the word lowers in both alternatives"));
    assert_eq!(s.matches("TargetBecame(0)").count(), 2, "{s}");
}

/// The release writes two printed abilities about spells this way too, so a
/// spell of both kinds would be wrong either way: the pair stays refused.
#[test]
fn two_alike_spell_casts_stay_refused() {
    let cast = |colour: &str| {
        format!(r#"{{"Spell":{{"event":"Cast","players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"spells":{{"args":"{colour}","kind":"Color"}}}}}}"#)
    };
    let event = format!(r#"{{"AnyOf":[{},{}]}}"#, cast("Blue"), cast("Red"));
    let Some(r) = judge(&card(&event, (ONE, "\"One\""))) else {
        return;
    };
    assert_eq!(r.expect_err("refused").join(";"), "shape:any of overlap");
}
