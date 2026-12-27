//! "Draw a card, then act on it" through the census (`lower::judge`;
//! CR 121.6c, 614.11b, 701.20a, 701.9a).
//!
//! The release writes the drawn card as `Transition { phase: After, result: r }`,
//! `r` the `result` id of a single-card `Draw`. It lowers to `ObjSet::Moved(i)`
//! (and `Matching` over it to `ObjSet::MovedWhere(i, filter)`), `i` the draw's
//! effect index; `Reveal` and `DiscardObjects` on any other set go to that
//! set's own reader.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// "Draw a card." with `result: 0`.
const DRAW_ONE: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":0},"kind":"Effect"}"#;

/// "Draw two cards." with `result: 0`.
const DRAW_TWO: &str = r#"{"args":{"operation":{"args":{"amount":{"args":2,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":0},"kind":"Effect"}"#;

/// "Reveal it." referencing `result`.
fn reveal_drawn(result: u32) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{{"args":{{"phase":"After","result":{result}}},"kind":"Transition"}}}},"kind":"Reveal"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// "Discard it." referencing `result`.
fn discard_drawn(result: u32) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{{"args":{{"phase":"After","result":{result}}},"kind":"Transition"}}}},"kind":"DiscardObjects"}},"result":4294967294}},"kind":"Effect"}}"#
    )
}

/// "If it isn't a land card, discard it." referencing `result`.
fn if_not_land_discard(result: u32) -> String {
    format!(
        r#"{{"args":{{"condition":{{"args":{{"args":{{"left":{{"args":{{"args":{{"filter":{{"args":"Land","kind":"CardType"}},"objects":{{"args":{{"phase":"After","result":{result}}},"kind":"Transition"}}}},"kind":"Matching"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"GreaterOrEqual","value":{{"args":1,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"kind":"Not"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}},"kind":"If"}}"#,
        discard_drawn(result)
    )
}

/// "Reveal your hand." (read by the shown-set reader, not by this one).
const REVEAL_HAND: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"}"#;

fn sorcery(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}],
"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

fn judge(instructions: &[&str]) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("drawn_follow_up: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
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
        card: json::parse(sorcery(instructions).as_bytes()).expect("sample JSON parses"),
    };
    Some(lower::judge(&schema, &rec))
}

fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities[0])
}

/// CR 121.6c, 701.20a, 701.9a: "draw a card and reveal it. If it isn't a land card, discard it."
#[test]
fn draw_reveal_if_not_land_discard_lowers() {
    let Some(r) = judge(&[DRAW_ONE, &reveal_drawn(0), &if_not_land_discard(0)]) else {
        return;
    };
    let l = r.expect("draw-reveal-discard lowers");
    let s = shown(&l);
    assert!(s.contains("Reveal(Moved(0))"), "{s}");
    assert!(s.contains("MovedWhere(0,"), "{s}");
    assert!(s.contains("Objects(Moved(0))"), "{s}");
}

/// A reveal of another set beside a drawn reveal goes to its own reader: "Draw a card and
/// reveal it. Reveal your hand." is the draw, the reveal of the drawn card and the reveal of
/// the hand, in that order (CR 121.6c, 701.20a). The drawn reveal does not become a hand
/// reveal, and the hand reveal is not read as the drawn card.
#[test]
fn another_reveal_beside_a_drawn_reveal_is_read_by_its_own_reader() {
    let Some(r) = judge(&[DRAW_ONE, &reveal_drawn(0), REVEAL_HAND]) else {
        return;
    };
    let l = r.expect("each reveal has a reader");
    let s = shown(&l);
    let want = "effects: [Draw(One(You), Fixed(1)), Reveal(Moved(0)), \
                Reveal(Zone { zone: Hand, players: Some(One(You)), filter: Card })]";
    assert!(s.contains(want), "{s}");
}

/// A reveal no reader takes still refuses beside a drawn reveal, and names the reveal.
#[test]
fn unread_reveal_keeps_its_refusal() {
    let other = REVEAL_HAND.replace(r#""zone":"Hand""#, r#""zone":"Graveyard""#);
    let Some(r) = judge(&[DRAW_ONE, &reveal_drawn(0), &other]) else {
        return;
    };
    let errs = r.expect_err("a graveyard is not revealed");
    assert!(!errs.is_empty(), "{errs:?}");
}

/// A fixed multi-card draw followed by a reveal lowers to `Draw(One(You), Fixed(2))`
/// and `Reveal(Moved(0))` (CR 121.2, 121.6c, 701.20a).
#[test]
fn multi_card_draw_reveal_lowers() {
    let Some(r) = judge(&[DRAW_TWO, &reveal_drawn(0)]) else {
        return;
    };
    let l = r.expect("multi-card draw reveal lowers");
    let s = shown(&l);
    assert!(s.contains("Draw(One(You), Fixed(2))"), "{s}");
    assert!(s.contains("Reveal(Moved(0))"), "{s}");
}

/// Both real cards in the pinned release with `{T}: Draw a card and reveal it.
/// If it isn't a land card, discard it.` lower cleanly.
#[test]
fn real_draw_reveal_discard_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("drawn_follow_up: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let targets = [
        "8ba2f559-f9bd-48ef-9fef-6dffe768f4ed",
        "dc81069b-b2cf-44b3-98fc-45bb24b815cb",
    ];
    let mut found = 0;
    rel.faces(|rec, _| {
        if targets.contains(&rec.oracle_id.as_str()) {
            let l = lower::judge(&schema, rec)
                .unwrap_or_else(|e| panic!("{} refused: {e:?}", rec.oracle_id));
            let s = shown(&l);
            assert!(s.contains("Reveal(Moved(0))"), "{}: {s}", rec.oracle_id);
            assert!(s.contains("Objects(Moved(0))"), "{}: {s}", rec.oracle_id);
            found += 1;
        }
    })
    .expect("faces");
    assert_eq!(found, targets.len());
}
