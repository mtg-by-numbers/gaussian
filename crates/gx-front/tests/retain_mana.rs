//! The M1+ retained-mana static through `lower::judge` (the census path), on
//! the release's own JSON shape: "you don't lose unspent red mana as steps and
//! phases end" lowers to a `Change::RetainMana` of the controller's static
//! (CR 500.5, 106.4). A colour list lowers to one change per colour; an empty
//! list refuses by shape.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{Colour, PlayerRef, PlayerSet};
use gx_ir::statics::Scope;

/// A creature with the one static, colours spliced into `COLORS`.
const FACE: &str = r#"{"abilities":[{"args":{"affected":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}},"changes":[{"args":{"RetainMana":{"colors":COLORS}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"Red"}],"power_toughness":[2,2],"subtypes":["Dragon"],"supertypes":[]}}"#;

fn judge(colors: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("retain_mana: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let card = FACE.replace("COLORS", colors);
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

/// CR 500.5, 106.4: red mana is retained by the controller's static.
#[test]
fn retain_red_lowers_to_retain_mana() {
    let Some(r) = judge(r#"["Red"]"#) else { return };
    let l = r.expect("the face lowers");
    let [Ability::Static(s)] = l.card.abilities.as_slice() else {
        panic!("{:?}", l.card.abilities);
    };
    assert_eq!(s.scope, Scope::Players(PlayerSet::One(PlayerRef::You)));
    assert_eq!(s.changes, vec![Change::RetainMana(Colour::R)]);
}

/// CR 500.5: two colours are two changes.
#[test]
fn two_colours_lower_to_two_changes() {
    let Some(r) = judge(r#"["Red","Green"]"#) else {
        return;
    };
    let l = r.expect("the face lowers");
    let [Ability::Static(s)] = l.card.abilities.as_slice() else {
        panic!("{:?}", l.card.abilities);
    };
    assert_eq!(
        s.changes,
        vec![Change::RetainMana(Colour::R), Change::RetainMana(Colour::G)]
    );
}

/// An empty colour list is no rule: it refuses by shape, never lowers to nothing.
#[test]
fn no_colours_refuses_by_shape() {
    let Some(r) = judge("[]") else { return };
    let got = r.err().unwrap_or_default();
    assert!(
        got.contains(&"shape:retain mana colours".to_owned()),
        "{got:?}"
    );
}
