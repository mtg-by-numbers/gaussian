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

/// An Equipment that makes a creature token as it enters and is attached to it.
const ARMED: &str = "ab28a801-6ab1-4db2-8ae2-c24bb4c10ebb";
/// A creature that puts two loyalty counters on the one planeswalker token its
/// controller has, made first if there is none.
const LOYAL: &str = "ecdfee75-15fd-41ea-89d4-4bfc1fa4d032";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

/// CR 701.3a, 608.2d: the token an instruction can act on alone is not asked for;
/// a case may name it once for each time, and no other object.
#[test]
fn the_only_token_an_instruction_acts_on_may_be_named() {
    if !have_release() {
        return;
    }
    let armed = "mana A = { white: 1, colorless: 1 };\n".to_owned()
        + &card("subject", ARMED, "A", "hand")
        + &card("bear", BEAR, "A", "battlefield");
    let loyal = "mana A = { colorless: 6 };\n".to_owned()
        + &card("subject", LOYAL, "A", "hand")
        + &card("second", LOYAL, "A", "hand")
        + &card("bear", BEAR, "A", "battlefield");
    let named = "A cast $subject;\nA choose for $subject choice 0 = $created_token_1;";
    legal(&armed, named, &["$created_token_1.power = 2"]);
    legal(&loyal, named, &[r#"$created_token_1.counter["loyalty"] = 2"#]);
    let again = "A cast $second;\nA choose for $second choice 0 = $created_token_1;";
    legal(&loyal, &format!("{named}\n{again}"), &[r#"$created_token_1.counter["loyalty"] = 4"#]);
    for state in [&armed, &loyal] {
        for wrong in [
            format!("{named}\nA choose for $subject choice 0 = $created_token_1;"),
            "A cast $subject;\nA choose for $subject choice 0 = $bear;".to_owned(),
        ] {
            let (code, out) = run(state, &wrong);
            assert_ne!(code, Code::Legal, "{wrong}\n{out}");
        }
    }
}

/// A creature that is sacrificed as it enters unless a noncreature card is discarded.
const HUNGRY: &str = "f7971f22-2689-4c6f-9fea-1afc4f5afed3";

/// CR 608.2d, 118.12: with nothing to discard the engine offers no choice. The
/// case's `false` is what happened, once; its `true` is not possible.
#[test]
fn an_offer_with_nothing_to_take_may_be_declined() {
    if !have_release() {
        return;
    }
    let state = "mana A = { black: 1, colorless: 1 };\n".to_owned()
        + &card("subject", HUNGRY, "A", "hand")
        + &card("bear", BEAR, "A", "hand");
    let cast = "A cast $subject;";
    let no = "A choose for $subject choice 0 = false;";
    legal(&state, &format!("{cast}\n{no}"), &["$subject.zone = A.graveyard"]);
    let yes = "A choose for $subject choice 0 = true;";
    for wrong in [format!("{cast}\n{yes}"), format!("{cast}\n{no}\n{no}\n{no}"), no.to_owned()] {
        let (code, out) = run(&state, &wrong);
        assert_ne!(code, Code::Legal, "{wrong}\n{out}");
    }
}

/// A sorcery that flips a coin: 1 damage to each creature and player, or a card for each player.
const FLIP: &str = "fb150d6a-5f81-4fd8-92b2-22a9615bfd4f";

/// CR 705.2: the call of a coin is taken once. What the flip decides is random, so
/// such a case is not judged; it is never a pass.
#[test]
fn a_coin_is_called_once_and_its_result_is_not_judged() {
    if !have_release() {
        return;
    }
    let state = "mana A = { red: 1 };\n".to_owned()
        + &card("subject", FLIP, "A", "hand")
        + &card("one", FOREST, "A", "library")
        + &card("two", FOREST, "B", "library");
    for call in ["true", "false"] {
        let one = format!("A choose for $subject choice 0 = {call};");
        let (code, out) = run(&state, &format!("A cast $subject;\n{one}"));
        assert_eq!(code, Code::Unsupported, "{out}");
        assert!(out.contains("rng:"), "{out}");
        let (_, out) = run(&state, &format!("A cast $subject;\n{one}\n{one}\n{one}\n{one}"));
        assert!(!out.contains("rng:"), "{out}");
        let (code, out) = run(&state, &one);
        assert_ne!(code, Code::Legal, "{out}");
    }
}
