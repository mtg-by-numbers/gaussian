//! The attack-history filter's lowering (M1Z-12; CR 508.7a, 603.4, 608.2c): a
//! filter that asks whether a candidate attacked the ability's controller this
//! combat lowers to `Filter::AttackedControllerThisCombat`, through
//! `lower::judge` (the census path). The card is the release's own JSON for
//! Oracle id ac675899; every other event shape, window, measure, binding or
//! comparison refuses by shape, never by guess.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::lower::filter::filter;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;

/// The release's card body for Oracle id ac675899, as the release prints it.
const CARD: &str = r#"{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]},"event":{"Batch":{"count":["GreaterOrEqual",{"args":2,"kind":"Constant"}],"event":{"Attack":{"attackers":{"args":"Creature","kind":"CardType"},"by":{"args":{"kind":"AbilityController"},"kind":"One"},"defenders":"Any"}},"including":null,"per":"Whole"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"condition":{"args":{"left":{"args":{"args":{"filter":{"kind":"Attacking"},"objects":{"args":{"filter":{"args":{"args":{"left":{"args":{"event":{"Attack":{"attackers":{"args":{"kind":"Candidate"},"kind":"SameObject"},"by":null,"defenders":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}}},"measure":"Occurrences","window":"ThisCombat"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"kind":"Condition"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"kind":"Matching"},"kind":"CountObjects"},"test":{"args":{"comparison":"Equal","value":{"args":0,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"EventSubject"},"kind":"One"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}]}},"kind":"If"}]},"event":{"Batch":{"count":["GreaterOrEqual",{"args":2,"kind":"Constant"}],"event":{"Attack":{"attackers":{"args":"Creature","kind":"CardType"},"by":{"args":{"kind":"AbilityController"},"kind":"OthersThan"},"defenders":"Any"}},"including":null,"per":"Whole"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":3},{"Color":"White"}],"power_toughness":[4,3],"subtypes":["Angel","Soldier"],"supertypes":[]},"name":"Firemane Commando","schema_version":235}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Attack History".into(),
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
        println!("attack_history: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// The two counted batch triggers of the card, each replaced by a lowered
/// single attack event, so the bodies and the filter are judged on their own.
fn with_plain_triggers() -> String {
    let plain = r#"{"Attack":{"attackers":{"args":"Creature","kind":"CardType"},"by":null,"defenders":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}}}"#;
    let mut out = CARD.to_owned();
    for by in [
        r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#,
        r#"{"args":{"kind":"AbilityController"},"kind":"OthersThan"}"#,
    ] {
        let batch = format!(
            r#"{{"Batch":{{"count":["GreaterOrEqual",{{"args":2,"kind":"Constant"}}],"event":{{"Attack":{{"attackers":{{"args":"Creature","kind":"CardType"}},"by":{by},"defenders":"Any"}}}},"including":null,"per":"Whole"}}}}"#
        );
        assert!(out.contains(&batch), "{batch} is not in the card");
        out = out.replacen(&batch, plain, 1);
    }
    out
}

/// CR 508.7a, 603.4, 608.2c: the release's `Condition` of an attack history
/// lowers to the declared-defender atom, and the face judges clean.
#[test]
fn the_release_filter_lowers_to_the_attack_atom() {
    let Some(r) = judge(&with_plain_triggers()) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let bodies: Vec<String> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { body, .. } => Some(format!("{:?}", body.effects)),
            _ => None,
        })
        .collect();
    // CR 508.7a, 608.2c: the attackers that did not attack the controller are
    // counted, and the event's player draws when there are none.
    assert_eq!(
        bodies,
        [
            "[Draw(One(You), Fixed(1))]",
            "[If { cond: Compare(Count(Zone { zone: Battlefield, players: None, \
             filter: AllOf([Permanent, AttackedControllerThisCombat, Attacking]) }), \
             Eq, Fixed(0)), then: [Draw(One(EventSubject), Fixed(1))], otherwise: [] }]"
        ]
    );
}

/// The card as printed lowers whole (M1Z-14; CR 508.1, 508.3a): its two
/// counted batch triggers are a player's declaration of two or more
/// attacking creatures, the controller's and another player's.
#[test]
fn the_counted_attack_batches_lower_to_attacks_with() {
    use gx_ir::ability::TriggerEvent;
    use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
    let Some(r) = judge(CARD) else {
        return;
    };
    let l = r.expect("the card lowers through the census");
    let events: Vec<&TriggerEvent> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { event, .. } => Some(event),
            _ => None,
        })
        .collect();
    let with = |players| TriggerEvent::AttacksWith {
        players,
        attackers: Filter::Type(CardType::Creature),
        min: 2,
    };
    assert_eq!(
        events,
        [
            &with(PlayerSet::One(PlayerRef::You)),
            &with(PlayerSet::Opponents(PlayerRef::You)),
        ]
    );
}

/// The first object filter `Condition` in `v`.
fn condition(v: &Value) -> Option<&Value> {
    if v.get("kind").and_then(Value::str) == Some("Condition") {
        return Some(v);
    }
    (v.arr().unwrap_or(&[]).iter().find_map(condition))
        .or_else(|| v.obj()?.iter().find_map(|(_, x)| condition(x)))
}

/// Any other window, measure, event shape, count or comparison keeps a named
/// refusal, never a lowering by guess. A tree that no longer names the candidate
/// keeps the kind.
#[test]
fn every_other_history_shape_refuses() {
    let cases = [
        (
            r#""window":"ThisCombat""#,
            r#""window":"ThisTurn""#,
            "shape:candidate other",
        ),
        (
            r#""measure":"Occurrences""#,
            r#""measure":"Total""#,
            "shape:candidate other",
        ),
        (
            r#""comparison":"GreaterOrEqual","value":{"args":1"#,
            r#""comparison":"GreaterOrEqual","value":{"args":2"#,
            "shape:candidate other",
        ),
        (
            r#""comparison":"GreaterOrEqual","value":{"args":1"#,
            r#""comparison":"Equal","value":{"args":1"#,
            "shape:candidate other",
        ),
        (
            r#""defenders":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}}},"measure""#,
            r#""defenders":"Any"}},"measure""#,
            "shape:candidate other",
        ),
        (
            r#""kind":"SameObject"},"by":null"#,
            r#""kind":"SameObject"},"by":{"args":{"kind":"AbilityController"},"kind":"One"}"#,
            "shape:candidate other",
        ),
        (
            r#""attackers":{"args":{"kind":"Candidate"},"kind":"SameObject"}"#,
            r#""attackers":{"args":"Creature","kind":"CardType"}"#,
            "ObjectFilter::Condition",
        ),
    ];
    for (from, to, why) in cases {
        let card = with_plain_triggers();
        assert!(card.contains(from), "{from} is not in the card");
        let card = card.replacen(from, to, 1);
        let v = json::parse(card.as_bytes()).expect("sample JSON parses");
        let e = filter(condition(&v).expect("a filter condition")).expect_err(to);
        assert_eq!(e, why, "{to}");
        if let Some(r) = judge(&card) {
            assert!(r.is_err(), "{to} must refuse");
        }
    }
}
