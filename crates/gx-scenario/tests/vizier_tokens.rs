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
    // CR 111.4: a token whose name nothing states is named by its subtypes and "Token".
    ok(
        &format!("{st}mana A = {{}};\n"),
        "A attack [$dino] at B;",
        &["$created_token_1.name = \"Treasure Token\""],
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

/// Planeswalker whose second printed ability amasses (CR 701.47a).
const AMASSER: &str = "de08f5d4-8868-4d0f-8c0e-d0d3a2105581";
/// Instant: counter target spell unless its controller pays {2}, then amass.
const SOFT_COUNTER: &str = "3ece897d-5b52-4fca-9f97-d7e864134c0b";
/// Cantrip instant the counter's target.
const CANTRIP: &str = "713332c1-5bd8-400f-bfff-c1ca0697a043";
/// Aura taking control of the enchanted creature.
const STEAL_AURA: &str = "cd0d7141-46d2-4aa3-bc77-6b3b4513803e";
/// Instant amassing for its caster (a choice when they control two Armies).
const AMASS_SPELL: &str = "a9720545-37f4-42f1-932f-13ef88c9ea72";
/// Basic green land.
const GREEN_LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";

/// The corpus names a token no fixture named in object-arena order (the
/// order the observation numbers them in), and a token made later can take a
/// slot an earlier object freed: the second Army made here is
/// `$created_token_1`, so a case that names it mid-way names it by that
/// number (CR 701.47a, 111.1).
#[test]
fn a_token_that_took_a_freed_slot_is_named_by_its_arena_order_mid_case() {
    if !have_release() {
        return;
    }
    let st = format!(
        "{}{}{}{}{}{}{}{}{}",
        card(AMASSER, "walker", "A", "battlefield", "controller = A; counters = {\"loyalty\": 5};"),
        card(GREEN_LAND, "draw", "A", "library", ""),
        card(BEAR, "witness", "B", "battlefield", "controller = B;"),
        card(CANTRIP, "bait", "A", "hand", ""),
        card(SOFT_COUNTER, "seed", "B", "hand", ""),
        card(STEAL_AURA, "control", "A", "hand", ""),
        card(AMASS_SPELL, "subject", "A", "hand", ""),
        "mana A = { blue: 6 };\n",
        "mana B = { blue: 1, colorless: 3 };\n",
    );
    // A's Army is made first, B's second and into the first one's freed slot;
    // stealing `$created_token_1` (B's) leaves A two Armies and the amass asks.
    ok(
        &st,
        "A activate $walker ability printed 2;\n\
         A cast $bait hold;\n\
         A pass priority;\n\
         B cast $seed targeting $bait;\n\
         A payment cancel;\n\
         A cast $control targeting $created_token_1;\n\
         A cast $subject targeting $witness;\n\
         A choose for $subject choice 0 = $created_token_2;",
        &[
            "$created_token_1.controller = A",
            "$created_token_2.controller = A",
            "$created_token_2.counter[\"+1/+1\"] = 3",
            "$created_token_1.counter[\"+1/+1\"] = 2",
        ],
    );
}

/// Instant that creates two 1/1 creature tokens.
const TWO_TOKENS: &str = "5b2364d7-a811-4595-a1b4-224c70555ffa";

/// The suite numbers the tokens still there: once the first is gone its name is the
/// next one's, for a target as for the source of an ability. With none left the name
/// is nobody's.
#[test]
fn the_name_of_a_token_that_is_gone_passes_to_the_next() {
    if !have_release() {
        return;
    }
    let mut st = "mana A = { white: 1, red: 3, colorless: 1 };\n".to_owned();
    st += &card(TWO_TOKENS, "two", "A", "hand", "");
    for jab in ["j1", "j2", "j3"] {
        st += &card(JAB, jab, "A", "hand", "");
    }
    let one = "A cast $two; A cast $j1 targeting $created_token_1;";
    let both = format!("{one} A cast $j2 targeting $created_token_1;");
    let out = ok(&st, one, &["$j1.zone = A.graveyard"]);
    assert!(out.contains("$created_token_1.power"), "{out}");
    let out = ok(&st, &both, &["$j2.zone = A.graveyard"]);
    assert!(!out.contains("$created_token_1."), "{out}");
    let (code, out) = once(&st, &format!("{both} A cast $j3 targeting $created_token_1;"));
    assert_ne!(code, Code::Legal, "{out}");
}
