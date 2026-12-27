//! "You may [move] target [object]. If you do, [effect]" as a trigger resolves
//! (CR 118.1, 601.2c, 608.2c, 608.2d): the release reads it as an optional
//! `PayCost` of a move of the announced target, but a cost never targets
//! (CR 601.2c). The lane lowers it, through `lower::judge` (the census path),
//! to one `Effect::May` of the move and the `If`'s effects. Hand-built JSON of
//! the release's shape; any other shape keeps its payment.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet};

const ENTERS: &str = r#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}}"#;

const TARGET_ONE: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}"#;
const TARGET_UP_TO: &str = r#"{"chooser":null,"constraints":[],"count":{"UpTo":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},"players":null,"slot":0}"#;

const EXILE: &str = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const THE_TARGET: &str = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;

const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":2,"kind":"Constant"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},"result":4294967295},"kind":"Effect"}"#;

/// The release's payment: move the one target to `dest`, `optional` or not.
fn pay(dest: &str, optional: bool) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"cost":{{"parts":[{{"Move":{{"destination":{dest},"selections":[{{"choose":null,"objects":{THE_TARGET}}}]}}}}]}},"optional":{optional},"player":{{"kind":"AbilityController"}}}},"kind":"PayCost"}},"result":0}},"kind":"Effect"}}"#
    )
}

/// `If PaymentChosen(0)` over `then`, nothing otherwise.
fn if_paid(then: &[&str]) -> String {
    format!(
        r#"{{"args":{{"condition":{{"args":0,"kind":"PaymentChosen"}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}},"kind":"If"}}"#,
        then.join(",")
    )
}

fn card(target: &str, instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[{target}]}},"body":{{"instructions":[{}]}},"event":{ENTERS},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}],"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}}],"power_toughness":[2,3],"subtypes":["Imp"],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Imp".into(),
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
        println!("move_target_cost: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(card)))
}

fn effects(l: &lower::Lowered) -> &[Effect] {
    let Ability::Triggered { body, .. } = &l.card.abilities[0] else {
        panic!("not a triggered ability: {:?}", l.card.abilities[0]);
    };
    &body.effects
}

/// CR 608.2d, 608.2c, 601.2c: the optional move of the announced target and
/// its "if you do" lower to one `May` of the move and the effect; no payment.
#[test]
fn a_may_move_of_the_target_is_not_a_payment() {
    for (dest, to) in [(EXILE, Destination::Exile), (HAND, Destination::Hand)] {
        let body = if_paid(&[GAIN]);
        let Some(r) = judge(&card(TARGET_ONE, &[&pay(dest, true), &body])) else {
            return;
        };
        let l = r.expect("the trigger face lowers through the census");
        let [Effect::May(inner)] = effects(&l) else {
            panic!("{:?}", effects(&l));
        };
        let [
            Effect::Move(ObjSet::One(ObjRef::Target(0)), d),
            Effect::GainLife(..),
        ] = inner.as_slice()
        else {
            panic!("{inner:?}");
        };
        assert_eq!(*d, to);
    }
}

/// What stands after the "if you do" is no part of the `May` (CR 608.2c).
#[test]
fn a_step_after_the_pair_stands_beside_the_may() {
    let body = if_paid(&[GAIN]);
    let Some(r) = judge(&card(TARGET_ONE, &[&pay(EXILE, true), &body, GAIN])) else {
        return;
    };
    let l = r.expect("the face lowers through the census");
    let [Effect::May(inner), Effect::GainLife(..)] = effects(&l) else {
        panic!("{:?}", effects(&l));
    };
    assert!(matches!(inner.as_slice(), [Effect::Move(..), Effect::GainLife(..)]));
}

/// An "up to one" target may be none, and a payment that is not optional is not a
/// "may": each keeps the payment.
#[test]
fn other_shapes_keep_the_payment() {
    let body = if_paid(&[GAIN]);
    let cases = [
        card(TARGET_UP_TO, &[&pay(EXILE, true), &body]),
        card(TARGET_ONE, &[&pay(EXILE, false), &body]),
    ];
    for c in &cases {
        let Some(r) = judge(c) else {
            return;
        };
        let l = r.expect("the face lowers through the census");
        assert!(
            matches!(
                effects(&l).first(),
                Some(Effect::Pay(_) | Effect::PayMust(_))
            ),
            "{:?}",
            effects(&l)
        );
    }
}
