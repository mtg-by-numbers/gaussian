//! The M1L-22 sweep through `lower::judge` (the census path), on the
//! release's own JSON for each Oracle id named beside it: "can't be blocked by
//! more than one creature" for the creatures you control with power 4 or
//! greater (78cb1f05, CR 509.1b), "Clues you control have exalted"
//! (84275aab, CR 702.83a, 613.1f) and "if it had counters on it" for a
//! permanent that left the battlefield (2579e9e0, CR 603.10a, 603.4).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::change::Change;

/// 78cb1f05: each creature you control with power 4 or greater can't be
/// blocked by more than one creature.
const BIG: &str = r#"{"abilities":[{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"property":"Power","test":{"args":{"comparison":"GreaterOrEqual","value":{"args":4,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"CombatGroup":{"amount":{"args":1,"kind":"Constant"},"comparison":"LessOrEqual","others_only":false,"participants":{"kind":"Any"},"role":"BlockedAttacker"}},"kind":"Rule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Green"}],"power_toughness":[6,5],"subtypes":["Troll"],"supertypes":[]}}"#;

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
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("sweep_m1l_22: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The one static of a lowered face.
fn changes(card: &str) -> Option<Vec<Change>> {
    let l = judge(card)?.expect("the face lowers through the census");
    let statics: Vec<_> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s.changes.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(statics.len(), 1, "{:?}", l.card.abilities);
    Some(statics[0].clone())
}

/// CR 509.1b: "can't be blocked by more than one creature" is a maximum of
/// one blocker, not a rule bit.
#[test]
fn at_most_one_blocker_lowers_to_a_maximum() {
    let Some(c) = changes(BIG) else { return };
    assert_eq!(c, vec![Change::MaxBlockers(1)]);
}

/// CR 509.1b: "at most two" keeps its own number.
#[test]
fn the_maximum_is_the_printed_number() {
    let two = BIG.replace(
        r#""args":1,"kind":"Constant""#,
        r#""args":2,"kind":"Constant""#,
    );
    let Some(c) = changes(&two) else { return };
    assert_eq!(c, vec![Change::MaxBlockers(2)]);
}

/// CR 509.1b: another comparison, amount or participant set is another rule
/// and refuses.
#[test]
fn other_blocker_limits_refuse() {
    let zero = BIG.replace(
        r#""args":1,"kind":"Constant""#,
        r#""args":0,"kind":"Constant""#,
    );
    let least = BIG.replace("LessOrEqual", "GreaterOrEqual");
    let others = BIG.replace(r#""others_only":false"#, r#""others_only":true"#);
    let creatures = BIG.replace(
        r#""participants":{"kind":"Any"}"#,
        r#""participants":{"kind":"Source"}"#,
    );
    for (what, card) in [
        ("zero", zero),
        ("least", least),
        ("others", others),
        ("participants", creatures),
    ] {
        let Some(r) = judge(&card) else { return };
        assert!(r.is_err(), "{what} lowered");
    }
}
