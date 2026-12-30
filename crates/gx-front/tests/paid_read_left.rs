//! A read of what a payment took that the paid-read lane cannot rewrite refuses the ability: the lowering
//! ends. A copy that kept such a read came back to the lane and was lowered again without end.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::ability::ability;

/// An end-step trigger whose controller may return another creature they control to its owner's hand, and
/// if they do, does `then`.
fn returns(then: &str) -> json::Value {
    let text = r#"{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[
      {"kind":"Effect","args":{"result":0,"operation":{"kind":"PayCost","args":{"optional":true,"player":{"kind":"AbilityController"},
        "cost":{"parts":[{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},
          "objects":{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"args":"Creature","kind":"CardType"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}}}}]}}]}}}}},
      {"kind":"If","args":{"condition":{"args":0,"kind":"PaymentChosen"},"otherwise":{"instructions":[]},"then":{"instructions":[THEN]}}}]},
      "event":{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"point":"EndStepBegins"}},
      "intervening_if":null,"limits":{"per_turn":null,"total":null},"resolution_exception":null}}"#;
    let text = text.replace("THEN", then);
    json::parse(text.as_bytes()).expect("json")
}

/// Counters on this permanent, as many as the power of what payment 0 took.
const COUNTERS: &str = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"PutCounters","args":{"placements":[{"kind":{"PowerToughness":[1,1]},
  "amount":{"kind":"ObjectProperty","args":{"information":"CurrentOrLastKnown","property":"Power","object":{"kind":"Recorded","args":{"by":null,"result":0}}}},
  "recipients":{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}},"selection":null}]}}}}"#;

/// CR 603.7c, 608.2h: a read in the arm is taken; one in the body of a delayed trigger is not, and refuses
/// the whole ability.
#[test]
fn a_paid_read_left_over_refuses_and_ends() {
    ability(&returns(COUNTERS)).expect("a read in the arm lowers");
    let later = format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"CreateDelayedTrigger","args":{{
          "event":{{"Turn":{{"players":{{"kind":"All"}},"point":"EndStepBegins"}}}},"body":{{"instructions":[{COUNTERS}]}}}}}}}}}}"#
    );
    ability(&returns(&format!("{COUNTERS},{later}"))).expect_err("a read in a later trigger refuses");
}
