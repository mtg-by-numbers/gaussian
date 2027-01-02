//! "You may forage; if you do, [effect]" (CR 701.61a, 118.12, 608.2c): the
//! release spells the forage as an optional `PayCost` whose one part is a
//! `PlayerAction` of the controller doing `Keyword(Forage)`. It lowers to the
//! payment of the forage cost part, as the `Keyword` spelling does, and the
//! `If` on it reads that payment. Hand-built JSON of the release's shape and
//! two real faces; every other shape keeps its refusal.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};
use gx_ir::effect::Effect;

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const NONE: u32 = u32::MAX;
const FORAGE_COUNTERS: &str = "5436bb0d-b5c7-43a9-8b3f-67cdc0dd0381";
const FORAGE_DRAW: &str = "5bf5739a-6322-4e6e-b41e-e7bdbb11b1ce";

fn eff(op: &str, a: &str, result: u32) -> String {
    format!(r#"{{"kind":"Effect","args":{{"operation":{{"kind":"{op}","args":{a}}},"result":{result}}}}}"#)
}

fn gain(n: u32) -> String {
    eff("GainLife", &format!(r#"{{"amount":{{"kind":"Constant","args":{n}}},"players":{{"kind":"One","args":{YOU}}}}}"#), NONE)
}

fn forage_as(actor: &str) -> String {
    eff("Keyword", &format!(r#"{{"action":"Forage","actor":{{"kind":"One","args":{actor}}}}}"#), NONE)
}

fn action_part(ins: &[String], player: &str) -> String {
    format!(r#"{{"PlayerAction":{{"body":{{"instructions":[{}]}},"player":{player}}}}}"#, ins.join(","))
}

fn pay(parts: &str, optional: bool) -> String {
    eff("PayCost", &format!(r#"{{"cost":{{"parts":[{parts}]}},"optional":{optional},"player":{YOU}}}"#), 0)
}

fn if_paid(then: &str) -> String {
    format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{then}]}}}}}}"#
    )
}

fn lowered(ins: &[String]) -> Result<Vec<Effect>, String> {
    let b = json::parse(format!(r#"{{"instructions":[{}]}}"#, ins.join(",")).as_bytes()).expect("sample JSON");
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

/// The forage action pays the forage cost: the same effects as the cost part
/// spelled as the keyword.
#[test]
fn an_optional_forage_is_the_optional_payment_of_the_forage_cost() {
    let part = action_part(&[forage_as(YOU)], YOU);
    let got = lowered(&[pay(&part, true), if_paid(&gain(2))]).expect("lowers");
    let keyword = pay(r#"{"Keyword":{"action":"Forage"}}"#, true);
    assert_eq!(got, lowered(&[keyword, if_paid(&gain(2))]).expect("the keyword spelling lowers"));
    assert!(matches!(got.as_slice(), [Effect::Pay(_), _]), "{got:?}");
}

/// Refused as a part of a cost, by the shape of the action (CR 118.12), or by the player who would do it.
fn refused(r: &str) -> bool {
    r.contains("CostPart::PlayerAction") || r.starts_with("shape:") || r == "PlayerRef::Opponent"
}

/// Another actor, a second instruction in the action and a different action keep the refusal.
#[test]
fn every_other_action_keeps_its_refusal() {
    let opp = r#"{"kind":"Opponent"}"#;
    let other = action_part(&[forage_as(opp)], YOU);
    let r = lowered(&[pay(&other, true), if_paid(&gain(2))]).expect_err("an opponent's forage");
    assert!(refused(&r), "{r}");
    let two = action_part(&[forage_as(YOU), gain(1)], YOU);
    let r = lowered(&[pay(&two, true), if_paid(&gain(2))]).expect_err("a forage and a gain");
    assert!(refused(&r), "{r}");
    let by = action_part(&[forage_as(YOU)], opp);
    let r = lowered(&[pay(&by, true), if_paid(&gain(2))]).expect_err("an opponent's action");
    assert!(refused(&r), "{r}");
}

/// The two real creatures that may forage when they enter lower in full.
#[test]
fn real_faces_of_an_optional_forage_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_forage: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut found: Vec<FaceRec> = Vec::new();
    rel.faces(|f, _| {
        if [FORAGE_COUNTERS, FORAGE_DRAW].contains(&f.oracle_id.as_str()) {
            found.push(f.clone());
        }
    })
    .expect("faces");
    assert!(found.len() >= 2, "the release has both");
    for f in &found {
        lower::judge(&Schema::new(&rel.schema).expect("schema"), f)
            .unwrap_or_else(|e| panic!("{} refused: {e:?}", f.oracle_id));
    }
}
