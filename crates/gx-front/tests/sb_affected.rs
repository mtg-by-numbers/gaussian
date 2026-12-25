//! "Untap them" after a pump of a set (sb-run7; CR 608.2c, 701.26b, 611.2a):
//! `SetTapped { Affected(r), tapped: false }` names the objects the earlier
//! `CreateContinuousEffect` with result `r` affected, so it lowers to
//! `Effect::Untap` of that effect's own set. A reference to an instruction
//! that is not such an effect keeps the `ObjectSet::Affected` refusal; after one
//! that changes control the untap names the group itself (`ObjSet::Affected`).

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::filter::ObjSet;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

/// "Creatures target player controls get +2/+2 until end of turn" (result 0).
fn pump(change: &str, result: u32) -> String {
    with_filter(
        r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}}]}"#,
        change,
        result,
    )
}

/// The same effect over the battlefield creatures that pass `filter`.
fn with_filter(filter: &str, change: &str, result: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{result},"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"Zone","args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}},"changes":[{change}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}"#
    )
}

const PUMP: &str = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":2},"toughness":{"kind":"Constant","args":2}}}"#;
const CONTROL: &str = r#"{"kind":"SetController","args":{"kind":"AbilityController"}}"#;

/// "Untap them": the objects of the effect with result `r`.
fn untap(r: u32) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"SetTapped","args":{{"objects":{{"kind":"Affected","args":{r}}},"tapped":false}}}}}}}}"#
    )
}

fn card(instructions: &[String]) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"Green"}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"kind":"Any"}},"kind":"Player","players":{{"kind":"All"}},"slot":0}}]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
        instructions.join(",")
    );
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
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

fn effects(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let c = lower::lower(&card(instructions))?;
    match &c.abilities[..] {
        [Ability::Spell(b)] => Ok(b.effects.clone()),
        other => panic!("one spell ability expected, got {other:?}"),
    }
}

/// CR 608.2c, 701.26b: the pump, then an untap of the same set.
#[test]
fn untap_them_untaps_the_pumped_set() {
    let es = effects(&[pump(PUMP, 0), untap(0)]).expect("lowers");
    let [Effect::Continuous(c), Effect::Untap(set)] = &es[..] else {
        panic!("a pump then an untap: {es:?}");
    };
    let Recipient::Objects(pumped) = &c.on else {
        panic!("the pump is on a set: {:?}", c.on);
    };
    assert_eq!(pumped, set, "the untap names the pumped objects");
}

/// A reference to a result no effect made keeps the refusal.
#[test]
fn a_reference_to_another_result_refuses() {
    let r = effects(&[pump(PUMP, 0), untap(1)]);
    assert!(r.is_err(), "refuses: {r:?}");
}

/// Whether the untap names the group the first effect took (`lanes::affected_set`)
/// instead of its description again.
fn kept(es: &[Effect]) -> bool {
    matches!(es, [Effect::Continuous(_), Effect::Untap(ObjSet::Affected(0))])
}

/// A set whose membership the effect itself moves (control) is the group fixed as the
/// effect began (CR 611.2c).
#[test]
fn a_control_change_keeps_the_group() {
    let r = effects(&[pump(CONTROL, 0), untap(0)]).expect("lowers");
    assert!(kept(&r), "the group: {r:?}");
}

/// A first that sets what its own filter reads is not read again by its description ("green creatures
/// become black", "each creature becomes an artifact"; CR 613.1d, 613.1e, 608.2c);
/// one that only adds does not; a colour change leaves a subtype test alone.
#[test]
fn a_change_of_what_the_filter_reads_keeps_the_group() {
    let t = |kind: &str, test: &str, change: &str| {
        let f = format!(r#"{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"{kind}","args":"{test}"}}]}}"#);
        !kept(&effects(&[with_filter(&f, change, 0), untap(0)]).expect("lowers"))
    };
    let set = |k: &str, a: &str, mode: &str| format!(r#"{{"kind":"{k}","args":{a}{mode}}}"#);
    let colours = |m: &str| format!(r#"{{"kind":"Colors","args":{{"mode":"{m}","colors":["Black"]}}}}"#);
    assert!(!t("Color", "Green", &colours("Set")) && t("Color", "Green", &colours("Add")));
    assert!(!t("CardType", "Creature", &set("SetCardTypes", r#"["Artifact"]"#, "")));
    assert!(t("CardType", "Creature", &set("AddCardType", r#""Artifact""#, "")));
    assert!(!t("Subtype", "Elf", &set("Subtypes", r#"{"Replace":{"Creature":["Goblin"]}}"#, "")));
    assert!(t("Subtype", "Elf", &set("Subtypes", r#"{"Add":["Goblin"]}"#, "")));
    assert!(t("Subtype", "Elf", &colours("Set")));
}
