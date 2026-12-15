//! The times a player cast a commander from the command zone this game (CR
//! 903.8, 601.2i): `EventHistory { Filtered { WasCastFrom { EventSubject,
//! Command }, Spell { Cast, you, State(Commander) } }, Occurrences, ThisGame }`
//! lowers to `Expr::CommanderCasts(You)`; any other history over `WasCastFrom`
//! keeps its refusal. Invented JSON in the release's shapes, and the pinned
//! release's faces by Oracle id (skipped with no release).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// The controller's casts, with the zone, spell filter and window varied.
fn history(zone: &str, spells: &str, window: &str) -> String {
    format!(
        r#"{{"kind":"EventHistory","args":{{"event":{{"Filtered":{{"condition":
        {{"kind":"WasCastFrom","args":{{"object":{{"kind":"EventSubject"}},"zone":"{zone}"}}}},
        "event":{{"Spell":{{"event":"Cast","players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "spells":{spells}}}}}}}}},"measure":"Occurrences","window":"{window}"}}}}"#
    )
}

const COMMANDER: &str = r#"{"kind":"State","args":"Commander"}"#;

fn count() -> String {
    history("Command", COMMANDER, "ThisGame")
}

/// A face with one ability `a`.
fn face(a: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
        "color_indicator":[],"mana_cost":[{{"Generic":2}}],"power_toughness":[2,2]}},
        "abilities":[{a}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Regent".into(),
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

/// A static of the controller's Spirits, "+1/+1 for each" of `n`.
fn pump(n: &str) -> String {
    format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{{"Objects":{{"kind":"Zone",
        "args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"AllOf",
        "args":[{{"kind":"Subtype","args":"Spirit"}},{{"kind":"ControlledBy","args":
        {{"kind":"One","args":{{"kind":"AbilityController"}}}}}}]}}}}}}}},
        "changes":[{{"kind":"Pump","args":{{"power":{n},"toughness":{n}}}}}]}}}}"#
    )
}

fn lowered(a: &str) -> Result<String, String> {
    lower::lower(&face(a)).map(|c| format!("{c:?}"))
}

/// Another zone, another spell filter and another window are another number.
#[test]
fn any_other_history_over_a_cast_keeps_its_refusal() {
    for (zone, spells, window) in [
        ("Hand", COMMANDER, "ThisGame"),
        ("Command", r#"{"kind":"CardType","args":"Creature"}"#, "ThisGame"),
        ("Command", COMMANDER, "ThisTurn"),
    ] {
        let e = lowered(&pump(&history(zone, spells, window))).expect_err("refuses");
        assert!(e.contains("EventHistory"), "{zone} {window}: {e}");
    }
}

/// The census names the two kinds only beside a count it does not lower.
#[test]
fn the_kinds_are_exempt_only_inside_the_count() {
    let Some(dir) = ogram::default_dir() else {
        println!("commander_casts: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let ok = lower::judge(&schema, &face(&pump(&count()))).expect("the count lowers");
    assert!(format!("{:?}", ok.card).contains("CommanderCasts"));
    let e = lower::judge(&schema, &face(&pump(&history("Hand", COMMANDER, "ThisGame"))))
        .expect_err("refuses");
    assert!(e.iter().any(|k| k == "Condition::WasCastFrom"), "{e:?}");
}

/// The release's faces by the first eight digits of the Oracle id, and what
/// each refuses with: none for the cards the count lowers whole.
const FACES: [(&str, &[&str]); 4] = [
    ("5564c782", &[]),
    ("67f0cef6", &[]),
    ("88d0a394", &[]),
    ("ead75ea4", &[]),
];

#[test]
fn the_release_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("commander_casts: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        let Some((id, want)) = FACES.iter().find(|(p, _)| f.oracle_id.starts_with(p)) else {
            return;
        };
        seen += 1;
        match (lower::judge(&schema, f), want.is_empty()) {
            (Ok(l), true) => assert!(format!("{:?}", l.card).contains("CommanderCasts(You)")),
            (Err(e), false) => assert_eq!(e, *want, "{id}"),
            (r, _) => panic!("{id}: {:?}", r.map(|l| l.kinds)),
        }
    })
    .expect("faces");
    assert_eq!(seen, FACES.len());
}

/// A static that takes `{1}` less from instants for each of `n`, for `who`.
fn reduction(who: &str, n: &str) -> String {
    format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{{"Players":{who}}},
        "changes":[{{"kind":"PlayerRule","args":{{"SpellCost":{{"modifier":{{"Reduce":
        {{"reductions":[{{"amount":{n},"color":null}}],"spill_into_generic":true}}}},
        "spells":{{"kind":"CardType","args":"Instant"}}}}}}}}]}}}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

/// CR 903.8, 601.2f: the casts scale a reduction of "you"; the same count
/// beside another cast zone or another seat keeps its refusal.
#[test]
fn a_cost_reduction_scaled_by_the_casts_lowers() {
    let ok = lowered(&reduction(YOU, &count())).expect("lowers");
    assert!(ok.contains("PerCommanderCast"), "{ok}");
    for n in [
        history("Hand", COMMANDER, "ThisGame"),
        history("Command", COMMANDER, "ThisTurn"),
    ] {
        assert!(lowered(&reduction(YOU, &n)).is_err(), "{n}");
    }
    let opp = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    assert!(lowered(&reduction(opp, &count())).is_err());
}

/// The release's face of the reduction lowers whole.
#[test]
fn the_release_cost_reduction_face_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("commander_casts: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        if f.oracle_id.starts_with("755230c3") {
            seen += 1;
            let l = lower::judge(&schema, f).expect("lowers");
            assert!(format!("{:?}", l.card).contains("PerCommanderCast"));
        }
    })
    .expect("faces");
    assert_eq!(seen, 1);
}
