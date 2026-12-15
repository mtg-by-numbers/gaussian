//! "You may pay any amount of {R}. When you do, it deals that much damage to any
//! target" through the census (`lower::judge`; CR 107.1b, 118.1, 603.12): the
//! cost part `ManaAnyNumberOfTimes` lowers to `CostPart::ManaAnyNumberOfTimes`,
//! and `Performed` of the payment lowers to `Expr::Performed` of its effect.
//! The card below is the release's own JSON, without its name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const DIES_AND_PAYS: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"body":{"instructions":[{"args":{"operation":{"args":{"cost":{"parts":[{"ManaAnyNumberOfTimes":[{"Color":"Red"}]}]},"optional":false,"player":{"kind":"AbilityController"}},"kind":"PayCost"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":"DamageRecipient","players":null,"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":{"additional":[],"amount":{"args":0,"kind":"Performed"},"preventable":true,"recipients":{"args":0,"kind":"Targets"},"rider":null,"source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967295},"kind":"Effect"}]},"condition":null,"performed":0},"kind":"ReflexiveTrigger"},"result":4294967294},"kind":"Effect"}]},"decider":{"kind":"AbilityController"}},"kind":"Optional"}]},"event":{"ZoneChange":{"from":"Battlefield","objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Graveyard"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"Red"},{"Color":"Red"}],"power_toughness":[4,4],"subtypes":["Dragon"],"supertypes":[]},"schema_version":239}"#;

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

/// The census verdict of the card `json`, `None` with no release.
fn judge(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_any: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

/// CR 107.1b, 118.12, 603.12: a `May` of one payment of any number of red
/// mana, then a reflexive trigger after it that deals the payment's amount.
#[test]
fn a_payment_of_any_amount_lowers_and_feeds_its_reflexive_trigger() {
    let Some(r) = judge(DIES_AND_PAYS) else {
        return;
    };
    let l = r.expect("the whole face lowers through the census");
    let s = format!("{:?}", l.card.abilities);
    assert!(s.contains("ManaAnyNumberOfTimes"), "{s}");
    assert!(s.contains("Reflexive { after: 0"), "{s}");
    assert!(s.contains("Performed(255)"), "{s}");
}
