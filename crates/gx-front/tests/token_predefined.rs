//! The predefined tokens of CR 111.10 as the release gives them: a table of
//! recipes in the parser's shape (name, types, colours, subtypes, words)
//! lowered and compared with what the rule defines (CR 111.10x, 205.3g). The
//! samples are written by hand; no card text.

gx_alloc::install!();

use gx_front::ir::effect::Effect;
use gx_front::json::parse;
use gx_front::lower::ability::effects_of;

/// (name json, card types, colours, subtypes as given, words, subtypes wanted)
type Row = (&'static str, &'static str, &'static str, &'static str, &'static str, &'static [&'static str]);

const ROWS: [Row; 6] = [
    // The release names this one and leaves its subtype out.
    (r#"{"Explicit":"Heartwood"}"#, r#""Artifact""#, r#""Red","Green""#, "", "Rules", &["Heartwood"]),
    (r#""FromSubtypes""#, r#""Artifact""#, "", r#""Treasure""#, "Rules", &["Treasure"]),
    (r#""FromSubtypes""#, r#""Artifact""#, "", r#""Clue""#, "Rules", &["Clue"]),
    (r#"{"Explicit":"Walker"}"#, r#""Creature""#, r#""Black""#, r#""Zombie""#, "Rules", &["Zombie"]),
    (r#"{"Explicit":"Cursed"}"#, r#""Enchantment""#, "", r#""Aura","Role""#, "Rules", &["Aura", "Role"]),
    // Only a recipe the rules define is completed.
    (r#"{"Explicit":"Heartwood"}"#, r#""Artifact""#, "", "", "CreatingEffect", &[]),
];

fn lower(row: &Row) -> Vec<String> {
    let (name, types, colours, subtypes, words, _) = row;
    let json = format!(
        r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],
        "states":[],"tapped":false}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},
        "tokens":[{{"amount":{{"args":1,"kind":"Constant"}},"recipe":{{"Defined":{{"abilities":[],
        "abilities_of":null,"card_types":[{types}],"chosen_color":false,
        "chosen_creature_type":false,"colors":[{colours}],"name":{name},
        "power_toughness":null,"subtypes":[{subtypes}],"supertypes":[]}}}},"words":"{words}"}}]}}}}"#
    );
    let v = parse(json.as_bytes()).expect("sample JSON parses");
    match effects_of(&v).expect("lowers").as_slice() {
        [Effect::CreateTokens(k)] => k.face.subtypes.clone(),
        other => panic!("unexpected effects {other:?}"),
    }
}

/// Red before the fix: the red and green artifact token lowered with no
/// subtype.
#[test]
fn each_predefined_token_has_the_subtypes_the_rule_gives() {
    for row in &ROWS {
        assert_eq!(lower(row), row.5, "{}", row.0);
    }
}
