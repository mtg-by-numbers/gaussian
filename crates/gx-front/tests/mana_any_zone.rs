//! The zone of the sources an ability restriction of mana names (CR 106.6,
//! 109.2c, 113.7, 602.2b): the reading's `permanents_only` lowers to
//! `ManaMore::ability_any_zone`.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::Effect;
use gx_ir::mana::Use;

fn lower(mana: &str, restriction: &str) -> Result<Effect, String> {
    let s = format!(
        r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":{restriction},"mana":{mana}}}}}"#
    );
    ability::effect(&parse(s.as_bytes()).expect("sample JSON parses"))
}

fn amount(colour: &str, n: u8) -> String {
    format!(r#"{{"Amount":{{"amount":{{"kind":"Constant","args":{n}}},"color":"{colour}"}}}}"#)
}

fn activate_in(sources: &str, permanents_only: bool) -> String {
    format!(r#"{{"ActivateAbility":{{"permanents_only":{permanents_only},"sources":{sources}}}}}"#)
}

fn artifact_filter() -> &'static str {
    r#"{"kind":"CardType","args":"Artifact"}"#
}

fn either_of(a: &str, b: &str) -> String {
    format!(r#"{{"Either":[{a},{b}]}}"#)
}

/// CR 106.6, 109.2c, 113.7, 602.2b: the reading's `permanents_only` is the zone
/// of the sources an ability restriction names: true the battlefield, false any
/// zone; a source filter of `Any` has none, and clauses that disagree refuse.
#[test]
fn an_ability_restriction_reads_permanents_only_as_its_zone() {
    let spell = r#"{"CastSpell":{"kind":"CardType","args":"Artifact"}}"#;
    let c = amount("Colorless", 1);
    let zone = |r: &str| match lower(&c, r) {
        Ok(Effect::AddManaMore(m)) => Ok((m.ability, m.ability_any_zone)),
        other => Err(other),
    };
    assert_eq!(
        zone(&either_of(spell, &activate_in(artifact_filter(), true))),
        Ok((Use::Artifact, false))
    );
    assert_eq!(
        zone(&either_of(spell, &activate_in(artifact_filter(), false))),
        Ok((Use::Artifact, true))
    );
    assert_eq!(
        zone(&activate_in(r#"{"kind":"Any"}"#, false)),
        Ok((Use::Any, false)),
        "any source has no zone to name"
    );
    // A subtype source beside its spells: the same flag.
    let dragon = r#"{"kind":"Subtype","args":"Dragon"}"#;
    let cast = r#"{"CastSpell":{"kind":"Subtype","args":"Dragon"}}"#;
    for any in [false, true] {
        let got = lower(&c, &either_of(cast, &activate_in(dragon, !any)));
        let Ok(Effect::AddManaMore(m)) = got else {
            panic!("a subtype pair lowers: {got:?}");
        };
        assert_eq!(m.ability_subtype.as_deref(), Some("Dragon"));
        assert_eq!(m.ability_any_zone, any);
    }
}
