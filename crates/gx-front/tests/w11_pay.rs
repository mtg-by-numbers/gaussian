//! The pay family's lowering (`gx_front::lower::pay`): a `PayCost` the
//! controller makes lowers to `Effect::Pay` when it is optional and to
//! `Effect::PayMust` when it is not, with the activation cost's parts (CR
//! 118.12, 608.2c), and `PaymentChosen` to `Cond::Paid`; another payer and a
//! payment that says nothing about `optional` refuse by name. The pay family
//! edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, families, flow, pay};
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::effect::Effect;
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
    assert_eq!(pay::VERSION, "pay/2");
    let f = families::ALL
        .iter()
        .find(|f| f.name == "pay")
        .expect("the family is registered");
    assert_eq!(f.version, "pay/2");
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

/// Another player's payment and one that says nothing about `optional` are
/// refused by name, so each is counted.
#[test]
fn another_payer_and_a_missing_optional_refuse() {
    let other = r#"{"args":{"kind":"All"},"kind":"FirstWilling"}"#;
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
