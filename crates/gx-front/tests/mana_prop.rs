//! Mana spent only to cast a colorless, multicolored or devoid spell lowers to `ManaMore::spell_prop`
//! (CR 106.6, 105.2, 702.114); a legendary spell keeps its refusal by name.

gx_alloc::install!();

use gx_front::json::parse;
use gx_front::lower::ability;
use gx_ir::effect::{Effect, Mana};
use gx_ir::mana::{ManaMore, SpellProp, Use};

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

fn prop(p: SpellProp) -> Effect {
    Effect::AddManaMore(Box::new(ManaMore {
        mana: vec![(Mana::C, 1)],
        spell: Use::Any,
        ability: Use::None,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: None,
        spell_prop: Some(p),
    }))
}

/// The three filters the printed cards use, as the grammar writes them.
#[test]
fn a_spell_property_is_the_mana_s_property() {
    let cast = |f: &str| format!(r#"{{"CastSpell":{f}}}"#);
    assert_eq!(lower(&cast(r#"{"kind":"Colorless"}"#)), Ok(prop(SpellProp::Colourless)));
    let multi = r#"{"kind":"Property","args":{"property":"ColorCount","test":{"kind":"Compare","args":{"comparison":"Greater","value":{"kind":"Constant","args":1}}}}}"#;
    assert_eq!(lower(&cast(multi)), Ok(prop(SpellProp::Multicoloured)));
    let devoid = cast(r#"{"kind":"HasKeyword","args":{"kind":"Devoid"}}"#);
    assert_eq!(lower(&devoid), Ok(prop(SpellProp::Devoid)));
}

/// A supertype keeps its refusal.
#[test]
fn other_properties_refuse_by_name() {
    let refused = Err("shape:mana restriction filter".to_owned());
    let legendary = r#"{"CastSpell":{"kind":"Supertype","args":"Legendary"}}"#;
    assert_eq!(lower(legendary), refused);
}
