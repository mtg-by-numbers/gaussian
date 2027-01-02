//! Driving tests for the values a case answers with in `gx-scenario::vizier::choice`: a place in a list
//! or a range, a number that is offered, a word of the list, and the source of a replacement effect
//! (CR 608.2d, 616.1). Needs `.cards/oracle-grammar`.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0"; // 2/2 vanilla, mana value 2
const ELF: &str = "f88db161-3d00-4f45-b2a4-cbdc4f8e5312"; // creature of mana value 1
const GIANT: &str = "342199e0-15b6-4824-83da-25caef2592b3"; // 3/3 of mana value 4
const FREE_CREATURE: &str = "7663ac7c-1de3-4250-b96a-fae9dbd66a27"; // 1/1 of mana value 0
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const BOLT: &str = "4457ed35-7c10-48c8-9776-456485fdf070"; // 3 damage to any target
const ODD_EVEN: &str = "0a11a3a8-ee5f-4caf-bf84-c8248e07c825"; // exiles each creature of the chosen quality
const RANGE: &str = "744b7e93-c893-4770-a3bb-6a45b7f8e4f7"; // destroys creatures of the chosen power or more
const OFFER: &str = "8ccb3bca-73da-450d-a9d0-61d3e2bd05a5"; // each other player may draw up to three cards
const PAIRS: &str = "ded0316f-5eed-4a80-91ad-ca236fd16f01"; // soulbond, 2/2
const LAND_TYPE: &str = "495214b5-2eab-4fe4-8879-a30a57a67163"; // a land becomes a chosen basic land type
const DOUBLER: &str = "68715465-6cf9-4006-87e9-31f227fe9ed3"; // damage is dealt twice over
const CAP: &str = "0edf0988-9ed8-4fe6-aa47-4921870f05a8"; // 3 or more damage to its controller is 2
const TWO_EACH: &str = "beef71f4-f607-4718-9fde-98e8d7871ce9"; // this turn, damage of 1 or more is 2
const TWICE_UNLESS: &str = "42e07167-b490-46ad-9b5c-b483a4bb64e3"; // lose 5 unless discard or sacrifice; twice
const ONE_OF_EACH: &str = "4abda0ad-0a2b-4bd9-81c7-56329e62311d"; // each player keeps one of each party role
const CIRCLE: &str = "df2738fe-9cd1-4347-8808-105fcfde1190"; // {1}: prevents damage of a chosen red source
const REVERSE: &str = "eaaf7c30-f463-4115-a40e-7dc717063413"; // prevents a chosen source's damage, gains that life
const CLERIC: &str = "a4fed66f-ef3c-4547-8612-46e65d63ef1f";
const ROGUE: &str = "44c437ca-5d36-4bb3-9450-baf0c93ff4ce";
const EVERY_TYPE: &str = "338f0ab6-f744-4e5a-a358-05e71b93758d"; // a creature of every type

fn on(id: &str, alias: &str, seat: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = {seat}; controller = {seat}; \
         zone = battlefield; controlled_since = before_current_turn; }}\n"
    )
}

fn hand(id: &str, alias: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = hand; }}\n")
}

fn library(seat: &str, aliases: &[&str]) -> String {
    let cards = (aliases.iter()).map(|a| format!("card oracle \"{FOREST}\" as ${a};"));
    let cards: Vec<_> = cards.collect();
    format!("zone {seat}.library bottom_to_top {{ {} }}\n", cards.join(" "))
}

/// Plays `actions` on `cards` with `mana` in A's pool; the verdict and what is observed.
fn play(mana: &str, cards: &[String], actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.asked\";\ncase = \"asked\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n\
         turn {{ number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n\
         mana A = {{ {mana} }};\n{}}}\nactions {{\n{actions}\n}}\n",
        cards.concat()
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn no_cards() -> bool {
    gx_front::ogram::default_dir().is_none()
}

fn sees(played: &(Code, String), facts: &[&str]) {
    assert_eq!(played.0, Code::Legal, "{}", played.1);
    for f in facts {
        let line = format!("{f};\n");
        assert!(played.1.contains(&line), "{f} missing from\n{}", played.1);
    }
}

/// A case counts even first and odd second.
#[test]
fn odd_or_even_is_answered_by_its_place() {
    if no_cards() {
        return;
    }
    let cards = [hand(ODD_EVEN, "s"), on(BEAR, "two", "A"), on(ELF, "one", "B")];
    let mana = "black: 1, colorless: 3";
    let even = play(mana, &cards, "A cast $s;\nA choose for $s choice 0 = 1;");
    sees(&even, &["$two.zone = exile", "$one.zone = battlefield"]);
    let odd = play(mana, &cards, "A cast $s;\nA choose for $s choice 0 = 2;");
    sees(&odd, &["$two.zone = battlefield", "$one.zone = exile"]);
}

/// "Choose a number between 0 and 13": the answer 4 is the fourth of them, 3.
#[test]
fn a_number_of_a_range_is_answered_by_its_place() {
    if no_cards() {
        return;
    }
    let cards = [hand(RANGE, "s"), on(BEAR, "two", "B"), on(GIANT, "three", "B")];
    let mana = "white: 5, colorless: 5";
    let three = play(mana, &cards, "A cast $s;\nA choose for $s choice 0 = 4;");
    sees(&three, &["$two.zone = battlefield", "$three.zone = B.graveyard"]);
    let below = play(mana, &cards, "A cast $s;\nA choose for $s choice 0 = 0;");
    assert_ne!(below.0, Code::Legal, "{}", below.1);
}

/// "May draw up to three cards" is answered with the number of cards.
#[test]
fn an_offered_number_is_that_number() {
    if no_cards() {
        return;
    }
    let cards = [
        hand(OFFER, "s"),
        library("A", &["a1"]),
        library("B", &["b4", "b3", "b2", "b1"]),
    ];
    let two = play(
        "blue: 2, colorless: 1",
        &cards,
        "A cast $s;\nB choose for $s choice 0 = 2;",
    );
    sees(&two, &["B.cards_drawn = 2", "$b3.zone = B.library"]);
}

/// With one creature to pair with the engine asks yes or no: that creature's name is the yes.
#[test]
fn the_only_partner_named_is_a_yes() {
    if no_cards() {
        return;
    }
    let cards = [on(PAIRS, "s", "A"), hand(FREE_CREATURE, "mate")];
    let paired = play(
        "",
        &cards,
        "A attack [$s] at B;\nA cast $mate;\nA choose for $s choice 0 = $mate;",
    );
    sees(&paired, &["$mate.zone = battlefield"]);
}

/// The word is found though an ability asks, not the card.
#[test]
fn a_basic_land_type_is_answered_by_its_word() {
    if no_cards() {
        return;
    }
    let cards = [on(LAND_TYPE, "s", "A"), on(FOREST, "f", "A")];
    for word in ["Island", "Mountain"] {
        let turned = play(
            "",
            &cards,
            &format!(
                "A activate $s ability printed 2 targeting $f;\nA choose for $s choice 0 = {word};"
            ),
        );
        sees(&turned, &[&format!("$f.subtypes = [\"{word}\"]")]);
    }
}

/// The source a number is for says which replacement effect applies first (CR 616.1).
#[test]
fn a_replacement_effect_is_answered_by_its_source() {
    if no_cards() {
        return;
    }
    let cards = [on(CAP, "cap", "B"), on(DOUBLER, "twice", "A"), hand(BOLT, "bolt")];
    let cast = "A cast $bolt targeting B;\nB choose for";
    // 3 is made 2, then doubled; or doubled to 6, then made 2.
    let first = play("red: 1", &cards, &format!("{cast} $cap choice 0 = 2;"));
    sees(&first, &["B.life = 16"]);
    let last = play("red: 1", &cards, &format!("{cast} $twice choice 0 = 1;"));
    sees(&last, &["B.life = 18"]);
}

/// The effect of a spell that resolved is the one that no object on offer is the source of.
#[test]
fn a_replacement_effect_of_a_resolved_spell_is_answered_by_that_spell() {
    if no_cards() {
        return;
    }
    let cards = [
        hand(TWO_EACH, "s"),
        on(DOUBLER, "twice", "A"),
        hand(BOLT, "bolt"),
        library("A", &["d0", "d1"]),
    ];
    let mana = "white: 1, colorless: 1, red: 1";
    let cast = "A cast $s;\nA cast $bolt targeting B;\nB choose for";
    let first = play(mana, &cards, &format!("{cast} $s choice 0 = 1;"));
    sees(&first, &["B.life = 16"]);
    let last = play(mana, &cards, &format!("{cast} $twice choice 0 = 2;"));
    sees(&last, &["B.life = 18"]);
}

/// "Repeat this process once": the refusal of the first offer is not a yes to the second (CR 118.12a).
#[test]
fn a_refused_offer_says_nothing_of_its_repeat() {
    if no_cards() {
        return;
    }
    // Two cards to discard, so that both ways are asked for each time.
    let theirs =
        |alias: &str| format!("card oracle \"{FOREST}\" as ${alias} {{ owner = B; zone = hand; }}\n");
    let cards = [
        hand(TWICE_UNLESS, "s"),
        on(BEAR, "b1", "B"),
        theirs("h1"),
        theirs("h2"),
    ];
    let refused = play(
        "black: 2, colorless: 3",
        &cards,
        "A cast $s targeting B;\nB choose for $s choice 0 = 3;\nB choose for $s choice 0 = 3;",
    );
    sees(&refused, &["B.life = 10", "$b1.zone = battlefield", "$h1.zone = B.hand"]);
}

/// The engine asks role by role; the list has no order, and one creature may have two roles.
#[test]
fn a_list_is_fitted_to_the_roles_asked_one_by_one() {
    if no_cards() {
        return;
    }
    let cards = [
        hand(ONE_OF_EACH, "s"),
        on(CLERIC, "cl", "B"),
        on(EVERY_TYPE, "all", "B"),
        on(ROGUE, "ro", "B"),
        on(ROGUE, "ro2", "B"),
    ];
    let kept = play(
        "white: 2, colorless: 3",
        &cards,
        "A cast $s;\nB choose for $s choice 0 = [$cl, $all, $ro];",
    );
    let keeps = ["$cl.zone = battlefield", "$all.zone = battlefield"];
    sees(&kept, &keeps);
    sees(&kept, &["$ro.zone = battlefield", "$ro2.zone = B.graveyard"]);
}

/// Both shields stand over the second player and have no source on the battlefield, so the number says which: a seat
/// is not the object in the slot of that number (CR 616.1).
#[test]
fn two_effects_with_no_source_are_told_apart_by_the_number() {
    if no_cards() {
        return;
    }
    let cards = [
        hand(BOLT, "bolt"),
        on(CIRCLE, "circle", "B"),
        format!("card oracle \"{REVERSE}\" as $reverse {{ owner = B; zone = hand; }}\n"),
        "mana B = { colorless: 2, white: 2 };\n".into(),
    ];
    for (n, life) in [(1, 23), (2, 20)] {
        let actions = format!(
            "A cast $bolt targeting B hold;\nA pass priority;\nB cast $reverse;\n\
             B choose for $reverse choice 0 = $bolt;\nA pass priority;\n\
             B activate $circle ability printed 1;\nB choose for $circle choice 0 = $bolt;\n\
             A pass priority;\nB pass priority;\nB choose for $reverse choice 0 = {n};"
        );
        sees(&play("red: 1", &cards, &actions), &[&format!("B.life = {life}")]);
    }
}
