//! "You may tap any number of untapped [permanents] you control" as an
//! effect resolves, the number tapped bound for the rest of the body (CR
//! 118.12, 701.26a, 608.2c): the optional `PayCost` of "any number" taps, the
//! `If PaymentChosen` and the `BindValue` of the count lower, through
//! `lower::judge` (the census path), to `Effect::TapAnyNumber`. The shape is
//! the release's own JSON for Oracle id c53ba31a; any other shape keeps its
//! refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, Zone};

const ATTACKS: &str =
    r#"{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}"#;

/// The release's payment: optionally tap any number of untapped Myr you control.
const PAY: &str = r#"{"args":{"operation":{"args":{"cost":{"parts":[{"ChangeTapState":{"selections":[{"choose":"AnyNumber","objects":{"args":{"filter":{"args":[{"args":"Myr","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Tapped"},"kind":"Not"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}]},"optional":true,"player":{"kind":"AbilityController"}},"kind":"PayCost"},"result":0},"kind":"Effect"}"#;

/// The release's `BindValue` of the number tapped.
const BIND: &str = r#"{"args":{"operation":{"args":{"value":{"args":{"args":{"component":[0],"payment":{"Resolution":0},"phase":"Before","view":"Performed"},"kind":"CostObjects"},"kind":"CountObjects"}},"kind":"BindValue"},"result":1},"kind":"Effect"}"#;

/// The release's pump: +X/+0 until end of turn.
const PUMP: &str = r#"{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"power":{"args":1,"kind":"BoundValue"},"toughness":{"args":0,"kind":"Constant"}},"kind":"Pump"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"}"#;

const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}"#;

/// `If PaymentChosen(0)` over `then`, nothing otherwise.
fn if_paid(then: &[&str]) -> String {
    format!(
        r#"{{"args":{{"condition":{{"args":0,"kind":"PaymentChosen"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}},"kind":"If"}}"#,
        then.join(",")
    )
}

fn triggered(instructions: &[&str]) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}},"event":{ATTACKS},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}"#,
        instructions.join(",")
    )
}

fn activated(instructions: &[&str]) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}},"cost":{{"parts":["TapSymbol"]}},"limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}},"kind":"Activated"}}"#,
        instructions.join(",")
    )
}

fn creature(ability: &str) -> String {
    format!(
        r#"{{"abilities":[{ability}],"characteristics":{{"card_types":["Artifact","Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":7}}],"power_toughness":[4,7],"subtypes":["Myr","Construct"],"supertypes":[]}}}}"#
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Myr".into(),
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
        println!("tap_any_number: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// CR 118.12, 701.26a: the payment, its `If` and the `BindValue` lower to
/// one `TapAnyNumber` binding register 1, and the pump reads that register.
#[test]
fn the_tap_any_number_trigger_lowers() {
    let body = if_paid(&[BIND, PUMP]);
    let Some(r) = judge(&creature(&triggered(&[PAY, &body]))) else {
        return;
    };
    let l = r.expect("the trigger face lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    let [Effect::TapAnyNumber { set, bind: 1 }, Effect::Continuous(_)] = body.effects.as_slice()
    else {
        panic!("{:?}", body.effects);
    };
    assert!(matches!(
        set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            filter: Filter::AllOf(_),
            ..
        }
    ));
    let text = format!("{:?}", body.effects);
    assert!(text.contains("Bound(1)"), "{text}");
}

/// The payment taps any number of a set: with no `If` over it, or an `If`
/// that holds an instruction a count of zero would show, the shape is not
/// the lane's and the read of the payment is refused.
#[test]
fn a_body_zero_would_show_refuses() {
    let gained = if_paid(&[BIND, PUMP, GAIN]);
    let Some(r) = judge(&creature(&triggered(&[PAY, &gained]))) else {
        return;
    };
    let e = r.expect_err("a gain under the If must refuse");
    assert!(e.iter().any(|k| k == "PaymentRef::Resolution"), "{e:?}");
    let bare = judge(&creature(&triggered(&[PAY, BIND, PUMP])));
    assert!(bare.is_some_and(|r| r.is_err()));
}

/// The same shape in an activated ability keeps every refusal: the lane
/// lowers only a trigger.
#[test]
fn an_activated_ability_keeps_its_refusals() {
    let body = if_paid(&[BIND, PUMP]);
    let Some(r) = judge(&creature(&activated(&[PAY, &body]))) else {
        return;
    };
    let e = r.expect_err("an activated ability must refuse");
    assert!(e.iter().any(|k| k == "PaymentRef::Resolution"), "{e:?}");
}

/// A mandatory payment is not a "may": the lane's shape needs the
/// `optional` flag, so the refusal stays.
#[test]
fn a_mandatory_payment_keeps_its_refusal() {
    let must = PAY.replace(r#""optional":true"#, r#""optional":false"#);
    let body = if_paid(&[BIND, PUMP]);
    let Some(r) = judge(&creature(&triggered(&[&must, &body]))) else {
        return;
    };
    assert!(r.is_err());
}
