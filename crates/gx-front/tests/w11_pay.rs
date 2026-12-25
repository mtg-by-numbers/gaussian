//! The pay family's lowering (`gx_front::lower::pay`): a `PayCost` the
//! controller makes lowers to `Effect::Pay` when it is optional and to
//! `Effect::PayMust` when it is not, with the activation cost's parts (CR
//! 118.12, 608.2c), and `PaymentChosen` to `Cond::Paid`; a payment by
//! another named player lowers to `Effect::PayBy`; a set of payers and a
//! payment that says nothing about `optional` refuse by name. The pay family
//! edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, families, flow, pay};
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, PlayerRef};
use gx_ir::flow::Cond;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn op(player: &str, optional: bool, parts: &str) -> Value {
    json(&format!(
        r#"{{"kind":"PayCost","args":{{"cost":{{"parts":{parts}}},"optional":{optional},"player":{player}}}}}"#
    ))
}

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TWO: &str = r#"[{"Mana":[{"Generic":2}]}]"#;

#[test]
fn pay_registers_its_kinds() {
    for k in ["Operation::PayCost", "Condition::PaymentChosen"] {
        assert!(pay::KINDS.contains(&k), "{k}");
    }
    let f = families::ALL
        .iter()
        .find(|f| f.name == "pay")
        .expect("the family is registered");
    assert_eq!(f.version, pay::VERSION);
    assert!(f.kinds.contains(&"Operation::PayCost"));
}

/// CR 118.12: "you may pay {2}" lowers to a payment of the cost.
#[test]
fn an_optional_payment_by_the_controller_lowers() {
    let e = ability::effect(&op(YOU, true, TWO)).expect("lowers");
    let Effect::Pay(p) = e else { panic!("{e:?}") };
    let want = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    assert_eq!(p.cost.parts, vec![CostPart::Mana(want)]);
}

/// CR 118.12, 701.9: a discard and a sacrifice are parts of the payment as
/// they are of an activation's cost.
#[test]
fn a_discard_is_a_part() {
    let parts = r#"[{"Discard":{"count":{"kind":"Constant","args":1},"filter":{"kind":"Any"},"random":false}}]"#;
    let e = ability::effect(&op(YOU, true, parts)).expect("lowers");
    let Effect::Pay(p) = e else { panic!("{e:?}") };
    assert!(matches!(
        p.cost.parts.as_slice(),
        [CostPart::Discard { count: 1, .. }]
    ));
}

/// CR 118.12: a payment that is not optional lowers to `Effect::PayMust`:
/// no yes-or-no is posed and `Cond::Paid` says whether the cost was paid.
#[test]
fn a_mandatory_payment_by_the_controller_lowers() {
    let e = ability::effect(&op(YOU, false, TWO)).expect("lowers");
    let Effect::PayMust(p) = e else {
        panic!("{e:?}")
    };
    let want = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    assert_eq!(p.cost.parts, vec![CostPart::Mana(want)]);
}

/// CR 118.12a: "counter target spell unless its controller pays {2}": the
/// target's controller pays, optional; a target player's payment that is
/// not optional keeps `must`.
#[test]
fn another_named_payer_lowers_to_pay_by() {
    let ctl = r#"{"kind":"ControllerOf","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;
    let e = ability::effect(&op(ctl, true, TWO)).expect("lowers");
    let Effect::PayBy(p) = e else { panic!("{e:?}") };
    assert_eq!(p.payer, PlayerRef::ControllerOf(ObjRef::Target(0)));
    assert!(!p.must);
    let want = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    assert_eq!(p.pay.cost.parts, vec![CostPart::Mana(want)]);
    let tp = r#"{"kind":"Target","args":{"slot":1,"index":0}}"#;
    let e = ability::effect(&op(tp, false, TWO)).expect("lowers");
    let Effect::PayBy(p) = e else { panic!("{e:?}") };
    assert_eq!(p.payer, PlayerRef::Target(1));
    assert!(p.must);
}

/// "Any player may pay" (CR 101.4, 118.12) keeps whom it is offered to as its payer.
#[test]
fn any_player_may_pay_keeps_the_players_asked() {
    let any = r#"{"args":{"kind":"All"},"kind":"FirstWilling"}"#;
    let e = ability::effect(&op(any, true, TWO)).expect("lowers");
    let Effect::PayBy(p) = e else { panic!("{e:?}") };
    assert_eq!(p.payer, PlayerRef::FirstWilling(gx_ir::players::Seats::All));
    assert!(!p.must);
}

/// A set of payers no loop visits and a payment that says nothing
/// about `optional` are refused by name, so each is counted.
#[test]
fn another_payer_and_a_missing_optional_refuse() {
    let other = r#"{"args":{"kind":"Matching"},"kind":"FirstWilling"}"#;
    assert_eq!(
        ability::effect(&op(other, true, TWO)).err().as_deref(),
        Some("shape:pay other player")
    );
    let silent = json(
        r#"{"kind":"PayCost","args":{"cost":{"parts":[{"Mana":[{"Generic":2}]}]},"player":{"kind":"AbilityController"}}}"#,
    );
    assert_eq!(
        ability::effect(&silent).err().as_deref(),
        Some("shape:pay mandatory")
    );
}

/// A cost part the activation cost does not take refuses by its own kind.
#[test]
fn an_unlowered_part_refuses_by_kind() {
    let parts = r#"[{"Reveal":{}}]"#;
    assert_eq!(
        ability::effect(&op(YOU, true, parts)).err().as_deref(),
        Some("CostPart::Reveal")
    );
}

/// CR 608.2c: `PaymentChosen n` lowers to `Cond::Paid(n)`; any other
/// condition keeps its own refusal.
#[test]
fn payment_chosen_lowers_to_paid() {
    let c = json(r#"{"kind":"PaymentChosen","args":1}"#);
    assert_eq!(flow::condition(&c), Ok(Cond::Paid(1)));
    // A malformed number and another kind keep their kind refusals.
    let bad = json(r#"{"kind":"PaymentChosen","args":{}}"#);
    assert_eq!(
        flow::condition(&bad).err().as_deref(),
        Some("Condition::PaymentChosen")
    );
    let other = json(r#"{"kind":"PlayerDid","args":{}}"#);
    assert_eq!(
        flow::condition(&other).err().as_deref(),
        Some("Condition::PlayerDid")
    );
}

/// CR 701.4a: "you may behold a Dragon" (`71cb48e2`) is a payment whose one
/// part is `CostPart::Behold` with the type as its quality; a count past one
/// keeps a refusal by name.
#[test]
fn a_behold_is_a_part() {
    let parts = r#"[{"Behold":{"count":{"args":1,"kind":"Constant"},"what":{"args":{"family":"CardsInHand","form":"IsCreatureType","operands":[{"args":{"family":"CreatureType","form":"Dragon"},"kind":"Vocabulary"}]},"kind":"Term"}}}]"#;
    let e = ability::effect(&op(YOU, true, parts)).expect("lowers");
    let Effect::Pay(p) = e else { panic!("{e:?}") };
    assert_eq!(
        p.cost.parts,
        vec![CostPart::Behold(gx_ir::filter::Filter::Subtype(
            "Dragon".into()
        ))]
    );
    let two = parts.replace(r#""args":1,"kind""#, r#""args":2,"kind""#);
    assert_eq!(
        ability::effect(&op(YOU, true, &two)).err().as_deref(),
        Some("shape:behold count")
    );
}
