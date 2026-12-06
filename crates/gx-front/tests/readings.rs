//! Selection file (`readings.toml`) and refusal list (`refusals.tsv`) tests.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower::Verdicts;
use gx_front::ogram::{self, FaceRec, Release};
use gx_front::readings::{self, Error, Selection};

#[test]
fn parse_accepts_a_cited_entry() {
    let text = r#"
# Comment line.
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "CR 603.2c"
"#;
    let sel = Selection::parse(text).expect("valid selection parses");
    assert_eq!(
        sel.reading("00000000-0000-0000-0000-000000000025", 0),
        Some(1)
    );
    assert_eq!(sel.reading("00000000-0000-0000-0000-000000000025", 1), None);
    assert_eq!(sel.reading("other", 0), None);
}

#[test]
fn an_entry_without_a_cite_is_refused() {
    let missing_cite = r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
"#;
    assert!(matches!(
        Selection::parse(missing_cite),
        Err(Error::NoCite { ref oracle_id }) if oracle_id == "00000000-0000-0000-0000-000000000025"
    ));

    let no_prefix = r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "603.2c"
"#;
    assert!(matches!(
        Selection::parse(no_prefix),
        Err(Error::NoCite { .. })
    ));

    let bad_number = r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "CR x"
"#;
    assert!(matches!(
        Selection::parse(bad_number),
        Err(Error::NoCite { .. })
    ));

    let bad_ruling = r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "ruling 2019-01-25"
"#;
    assert!(matches!(
        Selection::parse(bad_ruling),
        Err(Error::NoCite { .. })
    ));

    let ruling = r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "ruling 2019-01-25 the trigger resolves first"
"#;
    let sel = Selection::parse(ruling).expect("ruling cite parses");
    assert_eq!(
        sel.reading("00000000-0000-0000-0000-000000000025", 0),
        Some(1)
    );
}

#[test]
fn a_duplicate_entry_is_refused() {
    let dup = r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 0
cite = "CR 603.2c"

[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "CR 603.2c"
"#;
    assert!(matches!(
        Selection::parse(dup),
        Err(Error::Duplicate { ref oracle_id, face: 0 }) if oracle_id == "00000000-0000-0000-0000-000000000025"
    ));
}

#[test]
fn unexpected_fields_or_syntax_are_refused() {
    let unknown_key = r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "CR 603.2c"
extra = "nope"
"#;
    assert!(Selection::parse(unknown_key).is_err());

    let wrong_header = r#"
[other]
oracle_id = "00000000-0000-0000-0000-000000000025"
"#;
    assert!(Selection::parse(wrong_header).is_err());

    let field_before_table = r#"
oracle_id = "00000000-0000-0000-0000-000000000025"
"#;
    assert!(Selection::parse(field_before_table).is_err());
}

#[test]
fn the_committed_file_parses_and_every_entry_is_in_range() {
    let sel = Selection::parse(include_str!("../readings.toml")).expect("readings.toml parses");
    assert_eq!(&sel, readings::committed());
    if sel.is_empty() {
        return;
    }
    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = Release::open(&dir).expect("open release");
    let mut checked = 0usize;
    rel.faces(|f, line| {
        if let Some(k) = sel.reading(&f.oracle_id, f.face_index) {
            let raw = json::parse(line).expect("face json");
            let count = raw
                .get("readings")
                .and_then(Value::arr)
                .map_or(0, <[_]>::len);
            assert!(
                k < count,
                "readings.toml entry ({}, face {}) selects reading {k}, but face has {count}",
                f.oracle_id,
                f.face_index,
            );
            checked += 1;
        }
    })
    .expect("walk faces");
    assert_eq!(
        checked,
        sel.len(),
        "every committed readings.toml entry must match a face in the release"
    );
}

#[test]
fn refusals_tsv_lists_only_refused_cards_in_id_order() {
    let mut v = Verdicts::new();
    v.insert("c".to_owned(), vec!["Layout::z".to_owned()]);
    v.insert("b".to_owned(), Vec::new());
    v.insert(
        "a".to_owned(),
        vec!["Kind::X".to_owned(), "Status::y".to_owned()],
    );
    assert_eq!(
        readings::refusals_tsv(&v),
        "a\tKind::X,Status::y\nc\tLayout::z\n"
    );
}

#[test]
fn a_selection_picks_the_reading() {
    let face_json = br#"{
        "identity": {
            "provider_id": "00000000-0000-0000-0000-000000000025",
            "face_index": 0,
            "layout": "normal"
        },
        "name": "Stub Ambiguous",
        "status": "ambiguous",
        "context": {
            "printed_power_toughness": { "kind": "Absent" }
        },
        "readings": [
            { "card": { "tag": "reading-zero" } },
            { "card": { "tag": "reading-one" } }
        ]
    }"#;
    let sel = Selection::parse(
        r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "CR 603.2c"
"#,
    )
    .expect("selection parses");

    let parsed = json::parse(face_json).expect("face json parses");
    let rec = FaceRec::of_with(&sel, parsed);
    assert_eq!(rec.readings, 1);
    assert_eq!(rec.status, "unique");
    assert_eq!(
        rec.card.get("tag").and_then(Value::str),
        Some("reading-one")
    );

    // Out-of-range reading is ignored by FaceRec::of_with.
    let oob_sel = Selection::parse(
        r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 2
cite = "CR 603.2c"
"#,
    )
    .expect("oob selection parses");
    let parsed_oob = json::parse(face_json).expect("face json parses");
    let rec_oob = FaceRec::of_with(&oob_sel, parsed_oob);
    assert_eq!(rec_oob.readings, 2);
    assert_eq!(rec_oob.status, "ambiguous");
    assert_eq!(
        rec_oob.card.get("tag").and_then(Value::str),
        Some("reading-zero")
    );
}

/// A two-reading face with the given release `status`, as one parsed line.
fn two_reading_face(status: &str) -> Value {
    let text = format!(
        r#"{{
        "identity": {{
            "provider_id": "00000000-0000-0000-0000-000000000025",
            "face_index": 0,
            "layout": "normal"
        }},
        "name": "Stub Two Readings",
        "status": "{status}",
        "context": {{
            "printed_power_toughness": {{ "kind": "Absent" }}
        }},
        "readings": [
            {{ "card": {{ "tag": "reading-zero" }} }},
            {{ "card": {{ "tag": "reading-one" }} }}
        ]
    }}"#
    );
    json::parse(text.as_bytes()).expect("face json parses")
}

#[test]
fn a_selection_applies_only_to_an_ambiguous_face() {
    let sel = Selection::parse(
        r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "CR 603.2c"
"#,
    )
    .expect("selection parses");

    // A failed parse keeps its own status and readings: the selection is ignored.
    for status in ["partial", "failed", "unique"] {
        let rec = FaceRec::of_with(&sel, two_reading_face(status));
        assert_eq!(rec.status, status, "status {status} must be kept");
        assert_eq!(rec.readings, 2, "status {status} keeps both readings");
        assert_eq!(
            rec.card.get("tag").and_then(Value::str),
            Some("reading-zero"),
            "status {status} takes the first reading"
        );
    }

    // An ambiguous face with the same selection still becomes unique.
    let rec = FaceRec::of_with(&sel, two_reading_face("ambiguous"));
    assert_eq!(rec.status, "unique");
    assert_eq!(rec.readings, 1);
    assert_eq!(
        rec.card.get("tag").and_then(Value::str),
        Some("reading-one")
    );
}

/// `Selection::parse` of a one-entry file citing `CR <number>`.
fn parse_cr(number: &str) -> Result<Selection, Error> {
    Selection::parse(&format!(
        r#"
[[select]]
oracle_id = "00000000-0000-0000-0000-000000000025"
face = 0
reading = 1
cite = "CR {number}"
"#
    ))
}

#[test]
fn a_cr_cite_must_be_a_well_formed_rule_number() {
    for good in [
        "100", "603", "603.2", "603.2c", "702.19", "999.1a", "704.5aa",
    ] {
        assert!(parse_cr(good).is_ok(), "CR {good} must parse");
    }
    let accepted: Vec<&str> = [
        "0", "1", "60", "099", "1000", "603a", "603.", "603.2ccc", "603.c", "603.2C", "603.2c1",
        "704.5aaa", "704.5A", "603..2", "",
    ]
    .into_iter()
    .filter(|bad| !matches!(parse_cr(bad), Err(Error::NoCite { .. })))
    .collect();
    assert!(
        accepted.is_empty(),
        "malformed CR numbers parse: {accepted:?}"
    );
}

/// A `unique` face whose readings differ only in their notes (the release's
/// hybrid reminder named on another mana cost slot) is one reading; one whose
/// cards differ keeps both.
#[test]
fn readings_with_one_card_are_one_reading() {
    let face = |second: &str| {
        let text = format!(
            r#"{{
            "identity": {{ "provider_id": "00000000-0000-0000-0000-000000000026", "face_index": 0, "layout": "normal" }},
            "name": "Stub Noted Readings",
            "status": "unique",
            "context": {{ "printed_power_toughness": {{ "kind": "Absent" }} }},
            "readings": [
                {{ "card": {{ "tag": "same" }}, "notes": [{{ "args": {{ "slot": 0 }}, "kind": "ManaCost" }}] }},
                {{ "card": {{ "tag": "{second}" }}, "notes": [{{ "args": {{ "slot": 1 }}, "kind": "ManaCost" }}] }}
            ]
        }}"#
        );
        FaceRec::of_with(
            &Selection::default(),
            json::parse(text.as_bytes()).expect("face json parses"),
        )
    };
    let one = face("same");
    assert_eq!((one.readings, one.status.as_str()), (1, "unique"));
    assert_eq!(one.card.get("tag").and_then(Value::str), Some("same"));
    let two = face("other");
    assert_eq!((two.readings, two.status.as_str()), (2, "unique"));
}
