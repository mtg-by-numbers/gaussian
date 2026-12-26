//! Questions the engine does not ask because one answer alone is possible
//! (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Two lands that enter tapped unless a card is revealed: a Goblin, and an
/// Island or Mountain.
const GOBLIN_LAND: &str = "245469ff-72b6-4846-8a82-a1d29f4d09bb";
const TWO_LAND: &str = "7137aae6-260d-41de-8b4e-42a8cf752697";
/// A Goblin, a creature that is every type, and two basic lands.
const GOBLIN: &str = "50608184-90d3-43d2-a221-deb186c78323";
const EVERY: &str = "a61ef0cc-1da9-49f9-b0dc-01cf9f6205be";
const ISLAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_unasked: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.unasked\";\ncase = \"unasked\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str, seat: &str, zone: &str) -> String {
    let controller = if zone == "battlefield" {
        format!("controller = {seat}; ")
    } else {
        String::new()
    };
    format!("card oracle \"{id}\" as ${alias} {{ owner = {seat}; {controller}zone = {zone}; }}\n")
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

/// CR 614.12: a land that enters tapped unless a card is revealed asks nothing
/// with no such card in hand. The case's 1 then shows none; 2 shows a card.
#[test]
fn a_land_with_no_card_to_show_enters_tapped() {
    if !have_release() {
        return;
    }
    let hand = |land: &str, other: &str| card("land", land, "A", "hand") + &card("other", other, "A", "hand");
    let (none, shown) = (
        "A play $land;\nA choose for $land choice 0 = 1;",
        "A play $land;\nA choose for $land choice 0 = 2;",
    );
    let (tapped, untapped) = (&["$land.tapped = true"], &["$land.tapped = false"]);
    for (land, other) in [(GOBLIN_LAND, FOREST), (TWO_LAND, FOREST)] {
        legal(&hand(land, other), none, tapped);
        let (code, out) = run(&hand(land, other), shown);
        assert_ne!(code, Code::Legal, "{out}");
    }
    for (land, other) in [(GOBLIN_LAND, GOBLIN), (GOBLIN_LAND, EVERY), (TWO_LAND, ISLAND)] {
        legal(&hand(land, other), none, tapped);
        legal(&hand(land, other), shown, untapped);
    }
    // A land that asks nothing has no such answer.
    let (code, out) = run(&hand(FOREST, ISLAND), none);
    assert_ne!(code, Code::Legal, "{out}");
}
