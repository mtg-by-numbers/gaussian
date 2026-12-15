//! Devoid printed as a characteristic-defining static (SB-DEVOID; CR 702.114a,
//! 604.3, 105.2c): the static of the source alone whose one change sets no
//! colour lowers to `Keyword::Devoid` through `lower::judge` (the census path);
//! any other change list refuses by shape. The card is the release's own JSON
//! for Oracle id 01d202b9.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::keyword::Keyword;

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

/// The census verdict of the face, or `None` with no release.
fn judge(card: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("devoid_cda: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// 01d202b9: devoid with its reminder text, then flash and an ability.
const DEVOID: &str = r#"{"abilities":[{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"colors":[],"mode":"Set"},"kind":"Colors"}],"kind":{"CharacteristicDefining":{"contributes_to_color_identity":true,"keyword":{"args":{"keyword":{"kind":"Devoid"},"reminder":true},"kind":"WithReminder"}}}},"kind":"Static"},{"args":{"args":{"keyword":{"kind":"Flash"},"reminder":true},"kind":"WithReminder"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}],"kind":"AllOf"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}},"changes":[{"args":{"kind":"Hexproof"},"kind":"GrantKeyword"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":1},{"Color":"Green"},{"Color":"Blue"}],"power_toughness":[2,4],"subtypes":["Eldrazi","Drone"],"supertypes":[]},"schema_version":235}"#;

/// CR 702.114a, 604.3: the static lowers to the keyword and no static remains.
#[test]
fn devoid_lowers_to_the_keyword() {
    let Some(r) = judge(DEVOID) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    assert_eq!(
        l.card.abilities.first(),
        Some(&Ability::Keyword(Keyword::Devoid))
    );
    assert!(
        l.card
            .abilities
            .iter()
            .all(|a| !matches!(a, Ability::Static { .. })),
        "no static carries the colour change: {:?}",
        l.card.abilities
    );
}

/// CR 702.114a: a colour change that is not "no colour" is never dropped.
#[test]
fn devoid_with_another_colour_change_refuses_by_shape() {
    let wrong = DEVOID.replacen(r#""colors":[]"#, r#""colors":["Red"]"#, 1);
    assert_ne!(wrong, DEVOID);
    let Some(r) = judge(&wrong) else {
        return;
    };
    let why = r.expect_err("a coloured devoid refuses");
    assert!(why.iter().any(|w| w.contains("shape:devoid")), "{why:?}");
}
