//! "You may choose a colour; if you do, [effect reading it]" (`gx_front::lower::lanes::pay_by_doing`,
//! CR 118.12, 608.2c, 608.2d): the release's optional `PayCost` of the controller whose one
//! `PlayerAction` is one `ChooseValue` of a colour, then the `If` on it, lowers to one `Effect::May`
//! over the choice and the rest, the same ops as the plain "you may" spelling. A choice of another
//! player, or a choice that is a cast's additional cost, keeps its refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};
use gx_ir::effect::Effect;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
const EVANGEL: &str = "83b480ea-77c5-4e00-99d0-bea2a60a1bfe";
const CALLER: &str = "2ad60059-7a29-40a8-b595-3932f1222d33";

fn choose_colour(chooser: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"ChooseValue","args":{{"choosers":{{"kind":"One","args":{chooser}}},"kind":"Color","terms":{{"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"except":[],"options":[{{"args":{{"family":"ChoosableColor","form":"AnyColor","operands":[]}},"kind":"Term"}}],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}},"result":4294967295}}}}"#
    )
}

const GRANT: &str = r#"{"args":{"operation":{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Ally","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"args":{"Objects":{"filter":{"args":"Color","kind":"Chosen"},"kind":"Any"}},"kind":"Protection"},"kind":"GrantKeyword"}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},"result":4294967294},"kind":"Effect"}"#;

fn pay(chooser: &str, optional: bool, payer: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"PayCost","args":{{"cost":{{"parts":[{{"PlayerAction":{{"body":{{"instructions":[{}]}},"player":{chooser}}}}}]}},"optional":{optional},"player":{payer}}}}},"result":0}}}}"#,
        choose_colour(chooser)
    )
}

fn if_paid() -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{GRANT}]}}}}}}"#
    )
}

fn lowered(ins: &[String]) -> Result<Vec<Effect>, String> {
    let b = json::parse(format!(r#"{{"instructions":[{}]}}"#, ins.join(",")).as_bytes()).expect("sample JSON");
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

/// CR 608.2d: one question, then the colour; a no does nothing (CR 608.2c).
#[test]
fn a_colour_payment_is_one_may_over_the_choice_and_the_rest() {
    let got = lowered(&[pay(YOU, true, YOU), if_paid()]).expect("lowers");
    let plain = format!(
        r#"{{"kind":"Optional","args":{{"body":{{"instructions":[{},{GRANT}]}},"decider":{YOU}}}}}"#,
        choose_colour(YOU)
    );
    assert_eq!(got, lowered(&[plain]).expect("the plain spelling lowers"));
    assert!(matches!(got.as_slice(), [Effect::May(_)]), "{got:?}");
}

/// A payment that is not optional, a choice of another player and a payer that
/// is not the controller keep the shared lowering's refusal.
#[test]
fn every_other_colour_payment_keeps_its_refusal() {
    for ins in [
        [pay(YOU, false, YOU), if_paid()],
        [pay(TARGET, true, YOU), if_paid()],
        [pay(YOU, true, TARGET), if_paid()],
    ] {
        let e = lowered(&ins).err().unwrap_or_else(|| panic!("lowers, but should not"));
        assert!(e.contains("CostPart::PlayerAction") || e.starts_with("shape:"), "{e}");
    }
}

fn judged(id: &str) -> Option<Vec<Result<lower::Lowered, Vec<String>>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_choose_value: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut found: Vec<FaceRec> = Vec::new();
    rel.faces(|f, _| {
        if f.oracle_id == id {
            found.push(f.clone());
        }
    })
    .expect("faces");
    assert!(!found.is_empty(), "the release has {id}");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(found.iter().map(|f| lower::judge(&schema, f)).collect())
}

/// The real trigger lowers; the real cast cost that chooses a type keeps its refusal.
#[test]
fn real_faces_lower_or_refuse_by_shape() {
    if let Some(rs) = judged(EVANGEL) {
        for r in rs {
            r.unwrap_or_else(|e| panic!("{EVANGEL} refused: {e:?}"));
        }
    }
    if let Some(rs) = judged(CALLER) {
        for r in rs {
            let e = r.map(|_| ()).expect_err("an additional cost of a choice is refused");
            assert!(e.iter().any(|k| k == "CostPart::PlayerAction"), "{e:?}");
        }
    }
}
