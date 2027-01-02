//! A spending restriction "A or B or C" lowers whole: no alternative is
//! dropped (CR 106.6). What the engine has no class for the compile refuses.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::Effect;
use gx_ir::filter::Filter;

fn lower(alternatives: &[(&str, &str)]) -> Result<Effect, String> {
    let alts: Vec<String> = alternatives
        .iter()
        .map(|(k, a)| format!(r#"{{"kind":"{k}","args":"{a}"}}"#))
        .collect();
    let j = format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"mana":{{"Amount":{{"color":"Red","amount":{{"kind":"Constant","args":1}}}}}},"restriction":{{"CastSpell":{{"kind":"AnyOf","args":[{}]}}}}}}}}"#,
        alts.join(",")
    );
    ability::effect(&parse(j.as_bytes()).expect("JSON"))
}

const INSTANT: (&str, &str) = ("CardType", "Instant");
const SORCERY: (&str, &str) = ("CardType", "Sorcery");

/// The alternatives of the spells the mana casts.
fn kept(alternatives: &[(&str, &str)]) -> usize {
    let Ok(Effect::AddManaMore(m)) = lower(alternatives) else {
        panic!("{alternatives:?} does not lower")
    };
    match m.only.and_then(|o| o.spells) {
        Some(Filter::AnyOf(v)) => v.len(),
        other => panic!("{alternatives:?} lowers to {other:?}"),
    }
}

#[test]
fn instant_or_sorcery_lowers_in_either_order() {
    assert!(lower(&[INSTANT, SORCERY]).is_ok());
    assert!(lower(&[SORCERY, INSTANT]).is_ok());
}

#[test]
fn a_state_beside_instant_or_sorcery_is_kept() {
    assert_eq!(kept(&[INSTANT, ("State", "Kicked"), SORCERY]), 3);
}

#[test]
fn subtypes_beside_instant_or_sorcery_are_kept() {
    let (demon, spirit) = (("Subtype", "Demon"), ("Subtype", "Spirit"));
    assert_eq!(kept(&[demon, INSTANT, SORCERY, spirit]), 4);
}
