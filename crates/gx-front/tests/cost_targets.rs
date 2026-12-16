//! "Spells your opponents cast that target <objects> cost {2} more" (CR 115.1,
//! 601.2c, 601.2f): the release's `TargetsAny(Objects(set))` spell filter of a
//! `SpellCost` rule lowers to `Filter::HasTargetMatching`; granted to "creatures you
//! control with flying" (CR 613.1f, 113.10) it is one row of the granting permanent
//! over those creatures. A set that is not battlefield objects, and "this" outside
//! a grant, refuse.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::costred::Who;
use gx_front::ir::filter::Filter;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

const THIS: &str = r#"{"kind":"One","args":{"kind":"Source"}}"#;
const FLIERS: &str = r#"{"kind":"Zone","args":{"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},{"kind":"HasKeyword","args":{"kind":"Flying"}}]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}"#;
const PLAYER: &str = r#"{"kind":"Players","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

/// A `SpellCost` static over opponents' spells that target `set`, in the form of `kind`.
fn rule(set_kind: &str, set: &str) -> String {
    format!(
        r#"{{"kind":"Ordinary","affected":{{"Players":{{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}}}},"changes":[{{"kind":"PlayerRule","args":{{"SpellCost":{{"modifier":{{"Increase":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}}}},"spells":{{"kind":"TargetsAny","args":{{"kind":"{set_kind}","args":{set}}}}}}}}}}}]}}"#
    )
}

/// The same static granted to the creatures `of` (a set), or alone when `of` is empty.
fn card(inner: &str, of: &str) -> FaceRec {
    let ability = if of.is_empty() {
        format!(r#"{{"kind":"Static","args":{inner}}}"#)
    } else {
        format!(
            r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{{"Objects":{of}}},"changes":[{{"kind":"GrantAbility","args":{{"kind":"Static","args":{inner}}}}}]}}}}"#
        )
    };
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}],"power_toughness":[2,2]}},"abilities":[{ability}]}}"#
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

fn lowered(c: &FaceRec) -> Result<Ability, String> {
    let c = lower::lower(c)?;
    match &c.abilities[..] {
        [a] => Ok(a.clone()),
        other => panic!("one ability expected, got {other:?}"),
    }
}

/// The granted form is one opponents' cost increase over the grantees' filter.
#[test]
fn a_granted_this_is_the_grantees_filter() {
    let Ok(Ability::CostMod(m)) = lowered(&card(&rule("Objects", THIS), FLIERS)) else {
        panic!("a cost modifier expected");
    };
    assert_eq!((m.who, m.increase, m.pips.clone()), (Who::Opponents, true, vec![(None, 2)]));
    let Filter::HasTargetMatching(of) = &m.spells else {
        panic!("targets filter expected, got {:?}", m.spells);
    };
    assert!(matches!(&**of, Filter::AllOf(v) if v.contains(&Filter::Zone(gx_front::ir::filter::Zone::Battlefield))));
}

/// Outside a grant a battlefield set lowers as it is, and "this" has no grantee.
#[test]
fn an_ungranted_set_lowers_and_this_refuses() {
    let set = r#"{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}"#;
    let Ok(Ability::CostMod(m)) = lowered(&card(&rule("Objects", set), "")) else {
        panic!("a cost modifier expected");
    };
    assert!(matches!(m.spells, Filter::HasTargetMatching(_)));
    let e = lowered(&card(&rule("Objects", THIS), "")).unwrap_err();
    assert!(e.contains("spell targets set"), "{e}");
}

/// A player target is not an object target: the refusal stays.
#[test]
fn a_player_set_keeps_its_refusal() {
    assert!(lowered(&card(&rule("Players", PLAYER), FLIERS)).is_err());
}
