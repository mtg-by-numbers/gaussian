//! Mana that can't be spent to cast some spells (CR 106.6, 118.12): the prohibition lowers to a
//! `ManaMore` flagged `prohibition`, the spells it still pays in `spell`, and nothing else
//! (ability, cost-only frames) barred. Any other `Not` keeps its refusal by name.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Effect, Mana};
use gx_ir::mana::{ManaMore, Use};

fn lower(restriction: &str) -> Result<Effect, String> {
    let colourless = r#"{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Colorless"}}"#;
    ability::effect(
        &parse(
            format!(
                r#"{{"kind":"AddMana","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
                "restriction":{restriction},"mana":{colourless}}}}}"#
            )
            .as_bytes(),
        )
        .expect("sample JSON parses"),
    )
}

fn card(ty: &str) -> String {
    format!(r#"{{"kind":"CardType","args":"{ty}"}}"#)
}

fn not_cast_non(ty: &str) -> String {
    format!(
        r#"{{"Not":{{"CastSpell":{{"kind":"Not","args":{}}}}}}}"#,
        card(ty)
    )
}

fn prohibition(spell: Use) -> Effect {
    Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::C, 1)],
        spell,
        ability: Use::Any,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: true,
        of_chosen: None,
        spell_prop: None,
    }))
}

/// "Can't be spent to cast a nonartifact spell" is not "only artifact spells": it carries the
/// flag, so the compile pays every ability and every cost beside the artifact spells.
#[test]
fn a_ban_on_nonartifact_spells_is_a_prohibition() {
    assert_eq!(lower(&not_cast_non("Artifact")), Ok(prohibition(Use::Artifact)));
    assert_eq!(lower(&not_cast_non("Creature")), Ok(prohibition(Use::Creature)));
}

/// The plain "only" form is a different thing and keeps its own lowering.
#[test]
fn only_artifact_spells_is_not_a_prohibition() {
    let Ok(Effect::AddManaMore(m)) = lower(&format!(r#"{{"CastSpell":{}}}"#, card("Artifact")))
    else {
        panic!("lowers")
    };
    assert!(!m.prohibition);
}

#[test]
fn other_prohibitions_refuse_by_name() {
    let refused = Err("shape:mana restriction not".to_owned());
    // A ban on a spell of a type, not of "not that type".
    let plain = format!(r#"{{"Not":{{"CastSpell":{}}}}}"#, card("Artifact"));
    assert_eq!(lower(&plain), refused);
    // A ban on abilities.
    let ability = r#"{"Not":{"ActivateAbility":{"permanents_only":true,"sources":{"kind":"Any"}}}}"#;
    assert_eq!(lower(ability), refused);
    // A type the set has no use for.
    assert_eq!(lower(&not_cast_non("Enchantment")), refused);
}
