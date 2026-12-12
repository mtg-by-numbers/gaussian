//! Driving tests for activating a token's own (and granted) abilities by
//! printed line (`activate $created_token_1 ability printed N [producing C]`;
//! CR 111.1, 111.3, 111.10, 113.10a, 602.1, 605.1a) on fixtures of our own
//! using Oracle ids our scenarios already use. Needs the pinned release
//! (`.cards/oracle-grammar`): without it each test prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Enchantment: whenever one or more Dinosaurs you control attack, create that many Treasure tokens.
const DIG_SITE: &str = "9780d975-acbe-40c6-b444-1e1e6b772788";
/// Dinosaur creature (from scenarios/508/).
const RAPTOR: &str = "20e65887-c68c-4dc0-b74b-9ce093f40b06";
/// Instant with Gift a Food (from scenarios/702/).
const FOOD_GIFT: &str = "93596258-bb44-4aa3-833d-9a0ab16b5ec1";
/// Creature: upkeep trigger investigates for each opponent with more cards in hand (from scenarios/701/).
const SLEUTH: &str = "ab41243d-b178-4ebe-a7ac-bea37427be99";
/// Creature whose printed ability 2 removes three counters to create a 1/1 token (from vizier_aliases.rs).
const MAKER: &str = "46abaabe-7015-4d82-a5aa-2706b1f51bed";
/// Aura granting enchanted creature `{B}: +1/+1` (from vizier_aliases.rs).
const GRANT_AURA: &str = "f3f2db4b-4a07-453c-ae18-aeec0adc8d3d";
/// One-mana red instant dealing 2 damage to any target.
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// One-mana blue instant returning target creature to its owner's hand.
const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";
/// One-mana white creature.
const WHITE_ONE: &str = "09cc0faa-71d7-428b-9fc4-5ba09e244e89";
/// Vanilla 2/2 green creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// Basic blue land for paying Clue's `{2}` across turn transitions.
const BLUE_LAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_tokens: no .cards/oracle-grammar; skipped");
    false
}

fn once(state: &str, act: &str) -> (Code, String) {
    let h = "compliance = 5; id = \"gx.tok\"; case = \"tok\"; rules = \"r\"; oracle = \"o\";";
    let src =
        format!("{h} defaults = isolated_action_v3; state {{ {state} }} actions {{ {act} }}");
    let (code, o) = answer(src.as_bytes());
    (code, String::from_utf8(o).expect("UTF-8"))
}

fn ok(state: &str, act: &str, want: &[&str]) -> String {
    fn facts(s: &str) -> Vec<&str> {
        s.lines().filter(|l| !l.starts_with("action[")).collect()
    }
    let (code, out) = once(state, act);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, a2) = once(state, &format!("{act}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{a2}");
    assert_eq!(facts(&a2), facts(&out));
    for w in want {
        assert!(out.contains(&format!("{w};\n")), "{w} missing from\n{out}");
    }
    out
}

fn card(id: &str, alias: &str, owner: &str, zone: &str, extra: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = {owner}; zone = {zone}; {extra} }}\n")
}

#[test]
fn treasure_token_resolves_split_mana_ability_and_honours_producing() {
    if !have_release() {
        return;
    }
    let st = format!(
        "{}{}{}{}{}{}",
        card(DIG_SITE, "site", "A", "battlefield", "controller = A;"),
        card(
            RAPTOR,
            "dino",
            "A",
            "battlefield",
            "controller = A; controlled_since = before_current_turn;"
        ),
        card(JAB, "jab", "A", "hand", ""),
        card(BOUNCE, "bounce", "A", "hand", ""),
        card(WHITE_ONE, "w1", "A", "hand", ""),
        card(
            BEAR,
            "bear",
            "B",
            "battlefield",
            "controller = B; controlled_since = before_current_turn;"
        ),
    );
    // Attack with the Dinosaur to create a Treasure token ($created_token_1),
    // then sacrifice it producing red to cast a {R} spell (and no colour for white).
    ok(
        &format!("{st}mana A = {{}};\n"),
        "A attack [$dino] at B;\n\
         A activate $created_token_1 ability printed 1 producing red;\n\
         A cast $jab targeting B;",
        &["$jab.zone = A.graveyard", "A.spells_cast = 1"],
    );
    ok(
        &format!("{st}mana A = {{}};\n"),
        "A attack [$dino] at B;\n\
         A activate $created_token_1 ability printed 1 producing blue;\n\
         A cast $bounce targeting $bear;",
        &["$bear.zone = B.hand", "$bounce.zone = A.graveyard"],
    );
    // Without `producing`, the split mana group picks its first branch (white).
    ok(
        &format!("{st}mana A = {{}};\n"),
        "A attack [$dino] at B;\n\
         A activate $created_token_1 ability printed 1;\n\
         A cast $w1;",
        &["$w1.zone = battlefield"],
    );

    // Negative: Treasure cannot produce colourless mana -> illegal.
    let (code, out) = once(
        &st,
        "A attack [$dino] at B;\n\
         A activate $created_token_1 ability printed 1 producing colorless;",
    );
    assert_eq!(code, Code::Illegal, "{out}");

    // Negative: Treasure's 5-colour split mana ability is one printed line,
    // so printed 2 is past its own abilities (illegal, not ability 1's blue branch).
    let (code, out) = once(
        &st,
        "A attack [$dino] at B;\n\
         A activate $created_token_1 ability printed 2;",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn food_token_activates_its_own_non_mana_ability() {
    if !have_release() {
        return;
    }
    // Gift a Food to B; B activates the Food token to gain 3 life.
    let food_st = format!(
        "mana A = {{ white: 1 }};\nmana B = {{ colorless: 2 }};\n{}{}",
        card(FOOD_GIFT, "gift", "A", "hand", ""),
        card(BEAR, "bear", "A", "battlefield", "controller = A;"),
    );
    let out = ok(
        &food_st,
        "A cast $gift targeting $bear choosing { choice 0 = B; };\n\
         A pass priority;\n\
         B activate $created_token_1 ability printed 1;",
        &["B.life = 23"],
    );
    assert!(
        !out.contains("$created_token_1."),
        "sacrificed Food should cease to exist:\n{out}"
    );

    // Negative: activating Food with `producing green` is illegal (not a mana ability).
    let (code, out) = once(
        &food_st,
        "A cast $gift targeting $bear choosing { choice 0 = B; };\n\
         A pass priority;\n\
         B activate $created_token_1 ability printed 1 producing green;",
    );
    assert_eq!(code, Code::Illegal, "{out}");

    // Negative: too little mana to activate Food ({1} < {2}) is illegal.
    let low_food = format!(
        "mana A = {{ white: 1 }};\nmana B = {{ colorless: 1 }};\n{}{}",
        card(FOOD_GIFT, "gift", "A", "hand", ""),
        card(BEAR, "bear", "A", "battlefield", "controller = A;"),
    );
    let (code, out) = once(
        &low_food,
        "A cast $gift targeting $bear choosing { choice 0 = B; };\n\
         A pass priority;\n\
         B activate $created_token_1 ability printed 1;",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn clue_token_activates_its_own_draw_ability() {
    if !have_release() {
        return;
    }
    // Investigate at A's upkeep creates a Clue; A sacrifices it using two lands to draw a card.
    let clue_st = format!(
        "turn {{ number = 1; active = B; phase = ending; step = end; upcoming = [A, B]; }}\n\
         priority {{ holder = B; started_with = B; passed = []; }}\n\
         {}{}{}{}{}{}{}",
        card(SLEUTH, "sleuth", "A", "battlefield", "controller = A;"),
        card(BLUE_LAND, "l1", "A", "battlefield", "controller = A;"),
        card(BLUE_LAND, "l2", "A", "battlefield", "controller = A;"),
        card(BEAR, "bh", "B", "B.hand", ""),
        card(BEAR, "a1", "A", "A.library", ""),
        card(BEAR, "a2", "A", "A.library", ""),
        card(BEAR, "b1", "B", "B.library", ""),
    );
    let out = ok(
        &clue_st,
        "B pass priority;\nA pass priority;\n\
         A pass priority;\nB pass priority;\n\
         A activate $created_token_1 ability printed 1;",
        &["A.cards_drawn = 1"],
    );
    assert!(
        !out.contains("$created_token_1."),
        "sacrificed Clue should cease to exist:\n{out}"
    );
}

#[test]
fn vanilla_token_activates_granted_ability_at_printed_one() {
    if !have_release() {
        return;
    }
    let st = format!(
        "mana A = {{ black: 4, colorless: 2 }};\n{}{}",
        card(
            MAKER,
            "maker",
            "A",
            "battlefield",
            "controller = A; counters = {\"spore\": 3};"
        ),
        card(GRANT_AURA, "aura", "A", "hand", ""),
    );
    // Without the aura, the vanilla 1/1 token has no own or granted ability -> action:ability-printed.
    let (code, out) = once(
        &st,
        "A activate $maker ability printed 2;\n\
         A activate $created_token_1 ability printed 1;",
    );
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("action:ability-printed"), "{out}");

    // Enchanting the token grants `{B}: +1/+1` at printed 1.
    ok(
        &st,
        "A activate $maker ability printed 2;\n\
         A cast $aura targeting $created_token_1;\n\
         A activate $created_token_1 ability printed 1;",
        &["$created_token_1.power = 2", "$created_token_1.toughness = 2"],
    );
}
