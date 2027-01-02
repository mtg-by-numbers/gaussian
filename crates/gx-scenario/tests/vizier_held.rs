//! Answers the suite gives in another form or order than the engine asks:
//! an activation's block, a yes given by what follows it, a way of paying, a
//! chosen order (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// A creature of toughness 6.
const WALL: &str = "075fd933-689c-4199-85bd-e7994d936145";
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const PLAINS: &str = "bc71ebf6-2056-41f7-be35-b2e5c34afa99";
const SWAMP: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
/// An artifact creature that costs nothing.
const CONSTRUCT: &str = "7663ac7c-1de3-4250-b96a-fae9dbd66a27";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_held: no .cards/oracle-grammar; skipped");
    false
}

/// The answer to `actions` in the active player's first main phase, with
/// `pool` as that player's mana.
fn run(pool: &str, cards: &[String], actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.held\";\ncase = \"held\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\nturn {{ number = 2; active = A; \
         phase = precombat_main; step = none; upcoming = [B, A]; }}\nmana A = {{ {pool} }};\n\
         {}\n}}\nactions {{\n{actions}\n}}\n",
        cards.concat()
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn legal(pool: &str, cards: &[String], actions: &str, facts: &[&str]) {
    let (code, out) = run(pool, cards, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn there(alias: &str, id: &str, seat: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = {seat}; controller = {seat}; \
         zone = battlefield; controlled_since = before_current_turn; }}\n"
    )
}

fn held(alias: &str, id: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = hand; }}\n")
}

/// The active player's library, from the bottom.
fn library(cards: &[(&str, &str)]) -> String {
    let list: String = cards
        .iter()
        .map(|(alias, id)| format!("card oracle \"{id}\" as ${alias}; "))
        .collect();
    format!("zone A.library bottom_to_top {{ {list} }}\n")
}

/// CR 602.2b, 601.2c, 601.2d, 601.2h: the targets, the division and the
/// discard of one activation, each given to its own question.
#[test]
fn an_activation_block_answers_target_division_and_cost() {
    if !have_release() {
        return;
    }
    let cards = [
        there("mage", "011bb6cc-f1a1-4790-befc-373acabf63b8", "A"),
        there("wall", WALL, "B"),
        held("spare", FOREST),
        held("other", BEAR),
    ];
    let act = |cost: &str| {
        format!(
            "A activate $mage ability printed 1 choosing {{ discard = {cost}; \
             target_group 1 = [$wall, B]; divisions 1 = [1, 1]; }};"
        )
    };
    let pool = "red: 1, colorless: 2";
    legal(
        pool,
        &cards,
        &act("$spare"),
        &[
            "$spare.zone = A.graveyard",
            "$other.zone = A.hand",
            "$wall.damage = 1",
            "B.life = 19",
        ],
    );
    let (code, _) = run(pool, &cards, &act("$wall"));
    assert_eq!(code, Code::Illegal, "a permanent is no discard (CR 701.9a)");
}

/// CR 106.1a, 605.3b: a mode number of "in any combination of colours" is one
/// combination, two questions of the engine: here one green and one blue.
#[test]
fn a_combination_of_colours_is_one_number() {
    if !have_release() {
        return;
    }
    let cards = [
        there("sage", "d82618e7-494a-46d0-a19e-9cc647f96cfe", "A"),
        held("sky", "dd0da475-55d0-462e-bfac-6eeb5d39a099"),
    ];
    let go = |n: u32| {
        format!(
            "A activate $sage ability printed 1 choosing {{ mode_group 1 = [mode {n}]; }};\nA cast $sky;"
        )
    };
    legal("", &cards, &go(9), &["$sky.zone = battlefield"]);
    assert_eq!(
        run("", &cards, &go(1)).0,
        Code::Illegal,
        "two white pay no green"
    );
}

/// CR 603.12, 608.2d: "true" to a sacrifice with one candidate takes it, and
/// the target of what it sets off is the next answer.
#[test]
fn a_yes_with_one_candidate_takes_it() {
    if !have_release() {
        return;
    }
    let cards = [
        held("general", "ade54bb7-3df8-4578-add8-1f85afee57ab"),
        there("scrap", CONSTRUCT, "A"),
        there("wall", WALL, "B"),
    ];
    legal(
        "red: 2, colorless: 3",
        &cards,
        "A cast $general;\nA choose for $general choice 0 = true;\n\
         A choose for $general choice 0 = $wall;\nA pass priority;\nB pass priority;",
        &["$scrap.zone = A.graveyard", "$wall.damage = 4"],
    );
}

/// CR 115.7: naming the new target is the yes to changing it.
#[test]
fn a_new_target_named_is_the_yes_to_the_change() {
    if !have_release() {
        return;
    }
    let cards = [
        "mana B = { red: 1, colorless: 3 };\n".to_string(),
        held("turn", "07180afc-5c63-42e0-907b-0ed52f777165"),
        "card oracle \"bc6ee33a-4245-4edb-a6b3-0bdcc2883fbc\" as $stone { owner = B; zone = hand; }\n"
            .to_string(),
        there("mine", WALL, "A"),
        there("theirs", WALL, "B"),
    ];
    legal(
        "red: 1, colorless: 1",
        &cards,
        "A pass priority;\nB cast $stone targeting $mine hold;\nB pass priority;\n\
         A cast $turn targeting $stone hold;\nA pass priority;\nB pass priority;\n\
         A choose for $turn choice 0 = $theirs;\nA pass priority;\nB pass priority;",
        &["$mine.damage = 0", "$theirs.damage = 4"],
    );
}

/// CR 707.9, 614.12a: a number names the object to enter as a copy of, from
/// 1; the empty list is no copy.
#[test]
fn a_copy_on_entry_is_numbered_and_may_be_none() {
    if !have_release() {
        return;
    }
    let cards = [
        there("bear", BEAR, "A"),
        there("ally", "185316ff-6fb7-4b5c-8a60-3238674562a6", "B"),
        held("shifter", "0b0c02eb-4d9e-4fea-bad6-9ef5d7bb5295"),
    ];
    let go = |a: &str| {
        format!(
            "A cast $shifter;\nA choose for $shifter choice 0 = {a};\nA pass priority;\nB pass priority;"
        )
    };
    legal(
        "blue: 2",
        &cards,
        &go("1"),
        &["$shifter.zone = battlefield"],
    );
    legal("blue: 2", &cards, &go("[]"), &["$shifter.zone = A.graveyard"]);
}

/// CR 401.4: an order of the one card left is no question of the engine; it
/// must be the card that is left.
#[test]
fn the_order_of_one_card_left_is_checked() {
    if !have_release() {
        return;
    }
    let cards = [
        held("dream", "52124954-b0b6-492c-8d03-fe54c220facc"),
        there("wall", WALL, "B"),
        library(&[("under", FOREST), ("second", PLAINS), ("top", SWAMP)]),
    ];
    let go = |left: &str| {
        format!(
            "A cast $dream targeting $wall;\nA choose for $dream choice 0 = $second;\n\
             A choose for $dream choice 0 = ordered [{left}];"
        )
    };
    let pool = "blue: 1, red: 1, colorless: 3";
    legal(
        pool,
        &cards,
        &go("$top"),
        &["$second.zone = A.hand", "$top.zone = A.library"],
    );
    assert_eq!(
        run(pool, &cards, &go("$second")).0,
        Code::Illegal,
        "it is in the hand"
    );
}

/// CR 118.12a, 608.2d: a "true" and then a land takes the way that sacrifices
/// a land, though the engine asks the discard first.
#[test]
fn the_card_named_picks_the_way_to_pay() {
    if !have_release() {
        return;
    }
    let cards = [
        held("deal", "df020a47-1784-479b-9882-be77b7f30950"),
        held("one", BEAR),
        held("two", CONSTRUCT),
        there("land", SWAMP, "A"),
        library(&[("c", FOREST), ("b", FOREST), ("a", FOREST)]),
    ];
    let go = |n: &str| {
        format!(
            "A cast $deal;\nA choose for $deal choice 0 = true;\nA choose for $deal choice 0 = {n};"
        )
    };
    let pool = "red: 1, colorless: 1";
    legal(
        pool,
        &cards,
        &go("$land"),
        &["$land.zone = A.graveyard", "$one.zone = A.hand"],
    );
    legal(
        pool,
        &cards,
        &go("$one"),
        &["$land.zone = battlefield", "$one.zone = A.graveyard"],
    );
}

/// CR 701.23a: a search for one card of each of two descriptions takes a list
/// for each.
#[test]
fn a_search_of_two_descriptions_takes_two_lists() {
    if !have_release() {
        return;
    }
    let cards = [
        there("verge", "d9a10971-f32b-4978-952d-fed0a5bc9e36", "A"),
        library(&[("w", SWAMP), ("f", FOREST), ("p", PLAINS), ("x", BEAR)]),
    ];
    let go = |b: &str| {
        format!(
            "A activate $verge ability printed 3;\nA choose for $verge choice 0 = [$f];\n\
             A choose for $verge choice 0 = [{b}];"
        )
    };
    legal(
        "colorless: 2",
        &cards,
        &go("$p"),
        &["$f.zone = battlefield", "$p.zone = battlefield"],
    );
    assert_eq!(
        run("colorless: 2", &cards, &go("$w")).0,
        Code::Illegal,
        "a Swamp is neither"
    );
}

/// CR 700.2d: a mode named twice is chosen twice.
#[test]
fn a_mode_is_named_as_often_as_it_is_chosen() {
    if !have_release() {
        return;
    }
    let cards = [
        held("season", "31b5d0ad-3a4d-4f43-b0a9-c9f7a362680f"),
        there("one", BEAR, "A"),
        there("two", BEAR, "B"),
        "card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $dead { owner = A; zone = graveyard; }\n"
            .to_string(),
    ];
    // One Bear is dead and one is sacrificed, before the loss is counted.
    legal(
        "black: 2, colorless: 3",
        &cards,
        "A cast $season choosing { mode_group 1 = [mode 3, mode 1, mode 1]; };",
        &[
            "$one.zone = A.graveyard",
            "$two.zone = B.graveyard",
            "B.life = 18",
        ],
    );
}

/// CR 616.1, 122.1c, 701.19a: the object a case names is the source of the replacement effect it picks: the creature
/// of its shield counter's, the resolved spell of the regeneration's.
#[test]
fn the_named_source_picks_the_replacement() {
    if !have_release() {
        return;
    }
    let cards = [
        "card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $bear { owner = A; controller = A; \
         zone = battlefield; controlled_since = before_current_turn; counters = {\"shield\": 1}; }\n"
            .to_string(),
        held("ward", "0544b707-ec67-43e3-a25d-fd7005ab673d"),
        held("kill", "938b4e2c-88d9-4637-bc00-e228920c9a78"),
    ];
    let go = |of: &str| {
        format!(
            "A cast $ward targeting $bear;\nA cast $kill targeting $bear hold;\n\
             A pass priority;\nB pass priority;\nA choose for ${of} choice 0 = 1;"
        )
    };
    let pool = "white: 1, black: 3";
    // Regenerating taps it, the counter does not.
    for (of, tapped) in [("bear", false), ("ward", true)] {
        let (code, out) = run(pool, &cards, &go(of));
        assert_eq!(code, Code::Legal, "{of}\n{out}");
        let line = format!("$bear.tapped = {tapped};\n");
        assert!(out.contains(&line), "{of}\n{out}");
    }
}

/// CR 701.39a: the creature of least toughness, where there is one, is no
/// question; another one named is illegal.
#[test]
fn a_sole_creature_to_bolster_may_be_named() {
    if !have_release() {
        return;
    }
    let cards = [
        held("feast", "9812bdf9-98b6-4b4d-8381-a7bbb25069d8"),
        there("bird", "010c660a-a67b-48f0-a63a-15470eb89f69", "B"),
        there("bear", BEAR, "A"),
        there("wall", WALL, "A"),
    ];
    let go =
        |n: &str| format!("A cast $feast targeting $bird;\nA choose for $feast choice 0 = [{n}];");
    let pool = "green: 1, colorless: 4";
    legal(
        pool,
        &cards,
        &go("$bear"),
        &["$bear.power = 4", "$bear.toughness = 4"],
    );
    assert_eq!(
        run(pool, &cards, &go("$wall")).0,
        Code::Illegal,
        "not the least toughness"
    );
}

/// CR 603.3b, 603.3d: the case orders three abilities at once; the engine asks
/// the targets of each before the next is put.
#[test]
fn an_order_of_triggers_outlasts_their_targets() {
    if !have_release() {
        return;
    }
    let cards = [
        held("captain", "e09e7bb8-2665-4081-b75a-628a8bc0a3cd"),
        there("bear", BEAR, "A"),
        there("other", WALL, "A"),
    ];
    let start = "A cast $captain;\nA choose for $captain choice 0 = ordered ";
    let picks = "\nA choose for $created_ability_1 choice 0 = $bear;\n\
         A choose for $created_ability_2 choice 0 = $other;\n\
         A choose for $created_ability_3 choice 0 = $bear;\n\
         A pass priority;\nB pass priority;\nA pass priority;\nB pass priority;\n\
         A pass priority;\nB pass priority;";
    let pool = "green: 1, colorless: 5";
    legal(
        pool,
        &cards,
        &format!("{start}[1, 2, 3];{picks}"),
        &["$bear.power = 4", "$other.power = 2"],
    );
    let (code, _) = run(pool, &cards, &format!("{start}[1, 1, 3];"));
    assert_eq!(code, Code::Illegal, "no order names one twice");
}

/// CR 510.1c, 702.19b: the passes before an `assign` deal damage that has one
/// recipient; the line is still checked, and no trample means none to a player.
#[test]
fn damage_dealt_by_the_passes_is_still_checked() {
    if !have_release() {
        return;
    }
    let cards = [there("bear", BEAR, "A"), there("small", CONSTRUCT, "B")];
    let go = |shares: &str| {
        format!(
            "A attack [$bear] at B hold;\nA pass priority;\nB pass priority;\n\
             B block [$small -> $bear];\nA pass priority;\nB pass priority;\n\
             A assign combat_damage from $bear = [{shares}];"
        )
    };
    legal("", &cards, &go("$small: 2"), &["$small.zone = B.graveyard", "B.life = 20"]);
    assert_eq!(run("", &cards, &go("$small: 1, B: 1")).0, Code::Illegal, "no trample");
}
