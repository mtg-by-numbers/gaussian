//! A spending restriction "A or B or C" lowers whole or is refused: no
//! alternative is dropped (CR 106.6).

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::Effect;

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

fn refused(alternatives: &[(&str, &str)]) {
    assert_eq!(
        lower(alternatives),
        Err("shape:mana restriction filter".into()),
        "{alternatives:?}"
    );
}

#[test]
fn instant_or_sorcery_lowers_in_either_order() {
    assert!(lower(&[INSTANT, SORCERY]).is_ok());
    assert!(lower(&[SORCERY, INSTANT]).is_ok());
}

#[test]
fn a_state_beside_instant_or_sorcery_is_refused() {
    refused(&[INSTANT, ("State", "Kicked"), SORCERY]);
}

#[test]
fn subtypes_beside_instant_or_sorcery_are_refused() {
    let (demon, spirit) = (("Subtype", "Demon"), ("Subtype", "Spirit"));
    refused(&[demon, INSTANT, SORCERY, spirit]);
}
