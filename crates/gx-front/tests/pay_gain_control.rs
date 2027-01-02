//! "[Opponent] gains control of [permanent]. If they do, [effect]"
//! (`gx_front::lower::lanes::pay_by_doing`, CR 613.1b, 611.2a, 608.2b, 608.2c,
//! 609.3, 800.4b): mandatory `PayCost` with one `PlayerAction` doing an
//! indefinite `SetController` to that payer on a target or the source, then
//! `If(PaymentChosen)` with no else arm, lowers to `Effect::GainControlThen`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, PlayerRef};

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET0: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
const TARGET1: &str = r#"{"kind":"Target","args":{"index":0,"slot":1}}"#;
const SOURCE: &str = r#"{"kind":"Source"}"#;
const EV_SUBJ: &str = r#"{"kind":"EventSubject"}"#;

const REAL: [&str; 3] = [
    "5068eba6-ccf0-45f2-b0db-40f787ee3308",
    "70fbb378-d905-47cf-8c54-cc166a7867b3",
    "958c2a27-9fb1-42b4-a0ef-296584763a98",
];

fn draw_you(n: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":{n}}},"players":{{"kind":"One","args":{YOU}}}}}}},"result":4294967295}}}}"#
    )
}

fn pay_ctrl(payer: &str, on: &str, to: &str, dur: &str, optional: bool) -> String {
    let act = format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"One","args":{on}}}}},"changes":[{{"kind":"SetController","args":{to}}}],"duration":"{dur}","evaluation":"Snapshot","source":{SOURCE}}}}},"result":4294967295}}}}"#
    );
    format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"PayCost","args":{{"cost":{{"parts":[{{"PlayerAction":{{"body":{{"instructions":[{act}]}},"player":{payer}}}}}]}},"optional":{optional},"player":{payer}}}}},"result":0}}}}"#
    )
}

fn if_paid(then: &[String], otherwise: &[String], negated: bool) -> String {
    let base = r#"{"kind":"PaymentChosen","args":0}"#;
    let cond = if negated { format!(r#"{{"kind":"Not","args":{base}}}"#) } else { base.into() };
    format!(
        r#"{{"kind":"If","args":{{"condition":{cond},"otherwise":{{"instructions":[{}]}},"then":{{"instructions":[{}]}}}}}}"#,
        otherwise.join(","),
        then.join(",")
    )
}

fn lowered(ins: &[String]) -> Result<Vec<Effect>, String> {
    let b = json::parse(format!(r#"{{"instructions":[{}]}}"#, ins.join(",")).as_bytes()).unwrap();
    ability::body(Some(&b), Vec::new()).map(|b| b.effects)
}

/// CR 613.1b, 608.2c: target-opponent and event-player pairs lower; non-matching shapes refuse.
#[test]
fn control_transfer_lowers_or_refuses_by_shape() {
    let d = [draw_you(1)];
    for p in [
        pay_ctrl(TARGET0, TARGET1, TARGET0, "Indefinite", false),
        pay_ctrl(EV_SUBJ, SOURCE, EV_SUBJ, "Indefinite", false),
    ] {
        let got = lowered(&[p, if_paid(&d, &[], false)]).expect("lowers");
        assert!(matches!(got.as_slice(), [Effect::GainControlThen(..)]), "{got:?}");
    }
    for ins in [
        [pay_ctrl(TARGET0, TARGET1, TARGET0, "Indefinite", true), if_paid(&d, &[], false)],
        [pay_ctrl(TARGET0, TARGET1, TARGET0, "EndOfTurn", false), if_paid(&d, &[], false)],
        [pay_ctrl(TARGET0, TARGET1, YOU, "Indefinite", false), if_paid(&d, &[], false)],
        [pay_ctrl(TARGET0, TARGET1, TARGET0, "Indefinite", false), if_paid(&d, &d, false)],
        [pay_ctrl(TARGET0, TARGET1, TARGET0, "Indefinite", false), if_paid(&d, &[], true)],
    ] {
        let e = lowered(&ins).expect_err("should stay refused");
        let whose = e.starts_with("PlayerRef::");
        assert!(e.contains("CostPart::PlayerAction") || e.starts_with("shape:") || whose, "{e}");
    }
}

/// CR 611.2a, 613.1b: a target player gains control of the source or of one target for good, with
/// nothing after it; until end of turn, or of several permanents at once, stays refused.
#[test]
fn a_target_player_gains_control_of_one_permanent_for_good() {
    let gain = |objects: &str, dur: &str| {
        format!(
            r#"{{"kind":"Effect","args":{{"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{objects}}},"changes":[{{"kind":"SetController","args":{TARGET0}}}],"duration":"{dur}","evaluation":"Snapshot","source":{SOURCE}}}}},"result":4294967295}}}}"#
        )
    };
    let one = |on: &str| format!(r#"{{"kind":"One","args":{on}}}"#);
    for (on, want) in [(SOURCE, ObjRef::Source), (TARGET1, ObjRef::Target(1))] {
        let got = lowered(&[gain(&one(on), "Indefinite")]).expect("lowers");
        assert!(
            matches!(got.as_slice(), [Effect::GainControlThen(PlayerRef::Target(0), o, then)]
                if *o == want && then.is_empty()),
            "{got:?}"
        );
    }
    let several = r#"{"kind":"Targets","args":1}"#;
    for ins in [gain(&one(TARGET1), "EndOfTurn"), gain(several, "Indefinite")] {
        lowered(&[ins]).expect_err("should stay refused");
    }
}

/// All three real faces refused solely by this shape lower cleanly.
#[test]
fn real_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("pay_gain_control: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("pinned release opens");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut found: Vec<FaceRec> = Vec::new();
    rel.faces(|f, _| {
        if REAL.contains(&f.oracle_id.as_str()) {
            found.push(f.clone());
        }
    })
    .expect("faces");
    assert_eq!(found.len(), REAL.len());
    for f in &found {
        lower::judge(&schema, f).unwrap_or_else(|e| panic!("{} refused: {e:?}", f.oracle_id));
    }
}
