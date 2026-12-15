//! `ability printed N` on a land an Aura changed (docs/compliance.md#driving; CR 305.7, 613.1d, 613.1f).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A land with a printed colourless mana ability and a sacrifice ability.
const MARKET_LAND: &str = "86fb3749-37d6-48a6-8524-71e996850307";
/// An Aura: enchanted land is an Island.
const ISLAND_AURA: &str = "ed11efb6-1423-4ce0-be1d-9e0320124758";
/// An Aura: enchanted permanent is a colourless land with a colourless mana ability, other types and abilities lost.
const MOON_AURA: &str = "339a7418-9a29-4eae-a3c2-ea590d175936";
/// A land creature (Forest subtype) with no activated ability.
const ARBOR: &str = "e996cd67-739c-40f4-b276-0042acf26c71";
/// A two-subtype land (Forest Mountain) with no rules text.
const DUAL: &str = "c2ca3e20-23ca-4d2a-88a1-5e98ff884abb";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.aura-land\";\ncase = \"aura land\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn on(id: &str, alias: &str, zone: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = {zone}; }}\n")
}

#[test]
fn a_land_set_to_a_basic_type_activates_the_ability_that_type_gives_as_its_first() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 305.7: the old mana ability is gone and the Island's is the land's first.
    let state = format!(
        "mana A = {{ blue: 1 }};\n{}{}{}",
        on(BEAR, "o", "battlefield"),
        on(MARKET_LAND, "l", "battlefield"),
        on(ISLAND_AURA, "a", "hand")
    );
    let acts = "A cast $a targeting $l;\nA activate $l ability printed 1;";
    let (code, out) = run_once(&state, acts);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$l.tapped = true;"), "{out}");
    // The second printed ability (sacrifice a creature) is lost: refused.
    let (code, out) = run_once(
        &state,
        "A cast $a targeting $l;\nA activate $l ability printed 2 choosing { sacrifice = $o; };",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn lands_made_colourless_by_an_aura_activate_the_ability_it_gives() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 613.1d, 613.1f: a creature land (no activated ability) and a two-subtype
    // land keep their subtypes, lose all abilities and have one colourless mana ability.
    let arbor = format!(
        "card oracle \"{ARBOR}\" as $t {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = before_current_turn; }}\n"
    );
    let state = format!(
        "mana A = {{ blue: 2, colorless: 4 }};\n{arbor}{}{}{}",
        on(DUAL, "d", "battlefield"),
        on(MOON_AURA, "a1", "hand"),
        on(MOON_AURA, "a2", "hand")
    );
    let acts = "A cast $a1 targeting $t;\nA cast $a2 targeting $d;\n\
                A activate $t ability printed 1;\nA activate $d ability printed 1;";
    let (code, out) = run_once(&state, acts);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$t.tapped = true;"), "{out}");
    assert!(out.contains("$d.tapped = true;"), "{out}");
}
