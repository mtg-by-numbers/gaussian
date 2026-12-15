//! "Deals X damage to the player or planeswalker it's attacking" (CR 120.3,
//! 506.3, 508.1b): `DealDamage` with the recipients `AttackedBy(Source)`
//! lowers, through `lower::judge` (the census path), to `Effect::Damage` to
//! `Recipient::AttackedBy(Source)`, and with M1Z-9's tap the whole trigger of
//! the release's face for Oracle id c53ba31a is accepted. `AttackedBy` of any
//! other object, or outside a trigger, keeps its refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::ObjRef;
use gx_ir::value::Value as Num;

const ATTACKS: &str =
    r#"{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}"#;

/// The release's face for Oracle id c53ba31a, whole: its enters trigger and
/// the attack trigger that taps any number of Myr and hits what it attacks.
const FACE: &str = r#"{"abilities":[{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"entry":{"controller":null,"counters":[],"states":[],"tapped":false},"players":{"args":{"kind":"AbilityController"},"kind":"One"},"tokens":[{"amount":{"args":4,"kind":"Constant"},"recipe":{"Defined":{"abilities":[],"abilities_of":null,"card_types":["Artifact","Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":[],"name":"FromSubtypes","power_toughness":[{"args":1,"kind":"Constant"},{"args":1,"kind":"Constant"}],"subtypes":["Myr"],"supertypes":[]}},"words":"CreatingEffect"}]},"kind":"CreateTokens"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"cost":{"parts":[{"ChangeTapState":{"selections":[{"choose":"AnyNumber","objects":{"args":{"filter":{"args":[{"args":"Myr","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Tapped"},"kind":"Not"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}]},"optional":true,"player":{"kind":"AbilityController"}},"kind":"PayCost"},"result":0},"kind":"Effect"},{"args":{"condition":{"args":0,"kind":"PaymentChosen"},"otherwise":{"instructions":[]},"then":{"instructions":[{"args":{"operation":{"args":{"value":{"args":{"args":{"component":[0],"payment":{"Resolution":0},"phase":"Before","view":"Performed"},"kind":"CostObjects"},"kind":"CountObjects"}},"kind":"BindValue"},"result":1},"kind":"Effect"},{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"power":{"args":1,"kind":"BoundValue"},"toughness":{"args":0,"kind":"Constant"}},"kind":"Pump"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"},{"args":{"operation":{"args":{"amount":{"args":1,"kind":"BoundValue"},"preventable":true,"recipients":{"args":{"kind":"Source"},"kind":"AttackedBy"},"source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967294},"kind":"Effect"}]}},"kind":"If"}]},"event":{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"}],"characteristics":{"card_types":["Artifact","Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":7}],"power_toughness":[4,7],"subtypes":["Myr","Construct"],"supertypes":[]}}"#;

/// A damage instruction: `amount` damage by the source to `recipients`.
fn damage(amount: &str, recipients: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"amount":{amount},"preventable":true,"recipients":{recipients},"source":{{"kind":"Source"}}}},"kind":"DealDamage"}},"result":4294967294}},"kind":"Effect"}}"#
    )
}

const BY_SOURCE: &str = r#"{"args":{"kind":"Source"},"kind":"AttackedBy"}"#;
const TWO: &str = r#"{"args":2,"kind":"Constant"}"#;

fn triggered(instruction: &str) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{instruction}]}},"event":{ATTACKS},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}"#
    )
}

fn spell(instruction: &str) -> String {
    format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{instruction}]}}}},"kind":"Spell"}}"#
    )
}

fn creature(ability: &str) -> String {
    format!(
        r#"{{"abilities":[{ability}],"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}}],"power_toughness":[3,3],"subtypes":["Myr"],"supertypes":[]}}}}"#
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
        println!("attacked_by_damage: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

/// CR 120.3, 506.3: damage by the source to what it attacks lowers to the
/// attacked-by recipient.
#[test]
fn damage_to_what_the_source_attacks_lowers() {
    let Some(r) = judge(&creature(&triggered(&damage(TWO, BY_SOURCE)))) else {
        return;
    };
    let l = r.expect("the damage trigger lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    assert_eq!(
        body.effects,
        vec![Effect::Damage {
            to: Recipient::AttackedBy(ObjRef::Source),
            amount: Num::Fixed(2),
        }]
    );
}

/// CR 120.3, 508.1b, 701.26a: the release's whole face is accepted: the
/// attack trigger is the tap of any number, the pump by the number tapped and
/// the damage by it to what the source attacks.
#[test]
fn the_whole_face_is_accepted() {
    let Some(r) = judge(FACE) else {
        return;
    };
    let l = r.expect("the whole face lowers through the census");
    let Ability::Triggered { body, .. } = &l.card.abilities[1] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[1]);
    };
    let [
        Effect::TapAnyNumber { bind: 1, .. },
        Effect::Continuous(_),
        Effect::Damage { to, amount },
    ] = body.effects.as_slice()
    else {
        panic!("{:?}", body.effects);
    };
    assert_eq!(*to, Recipient::AttackedBy(ObjRef::Source));
    assert_eq!(*amount, Num::Bound(1));
}

/// The recipient of any other object's attack is not the lane's: it keeps
/// the census refusal.
#[test]
fn another_object_keeps_the_refusal() {
    let other = BY_SOURCE.replace(
        r#"{"kind":"Source"}"#,
        r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"Target"}"#,
    );
    let Some(r) = judge(&creature(&triggered(&damage(TWO, &other)))) else {
        return;
    };
    assert!(r.is_err());
}

/// A spell has no source attacking: the recipient keeps its refusal there.
#[test]
fn a_spell_keeps_the_refusal() {
    let Some(r) = judge(&creature(&spell(&damage(TWO, BY_SOURCE)))) else {
        return;
    };
    let e = r.expect_err("a spell must refuse");
    assert!(e.iter().any(|k| k == "Recipients::AttackedBy"), "{e:?}");
}
