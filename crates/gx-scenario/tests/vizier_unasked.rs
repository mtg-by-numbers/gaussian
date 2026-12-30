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

/// A creature that ventures into the dungeon, and the lands and creatures around it.
const VENTURER: &str = "a53baf90-8d0c-4900-9f24-893ad31628ec";
const GIANT: &str = "342199e0-15b6-4824-83da-25caef2592b3";
const RING: &str = "6ad8011d-3471-4369-9d68-b264cc027487";
/// Dungeons of three rooms and of nine, whose first has one next room.
const TOMB: &str = "d2ea2605-0ca0-4782-851d-e706bd0114e4";
const MAGE: &str = "30d0398c-bf5a-4b30-936f-afdb5a109b4b";

/// A library, bottom card first.
fn library(cards: &[(&str, &str)]) -> String {
    let cards: Vec<String> = (cards.iter())
        .map(|(alias, id)| format!("card oracle \"{id}\" as ${alias};"))
        .collect();
    format!("zone A.library bottom_to_top {{ {} }}\n", cards.join(" "))
}

fn illegal(state: &str, actions: &str) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Illegal, "{actions}\n{out}");
}

/// Both players of two pass.
const RESOLVE: &str = "A pass priority;\nB pass priority;\n";

/// CR 701.49a: the dungeon a venture begins is named, and one the engine does not offer is refused.
/// CR 701.49b: the only next room is entered with no question, and the case's 0 for it is taken once.
#[test]
fn a_dungeon_is_named_and_its_only_next_room_is_number_0() {
    if !have_release() {
        return;
    }
    let dir = gx_front::ogram::default_dir().expect("the release");
    let rel = gx_front::ogram::Release::open(&dir).expect("release");
    let all = gx_front::lower::dungeon::cards(&rel).expect("the dungeons");
    let begin = |id: &str| {
        let one = all.cards.iter().find(|d| d.oracle_id == id);
        let name = one.map_or("no dungeon", |d| d.name.as_str());
        format!(
            "A activate $door ability printed 2;\nA choose for $door choice 0 = dungeon \"{name}\";\n"
        )
    };
    let state = "mana A = { blue: 2, colorless: 8 };\n".to_string()
        + &card("door", VENTURER, "A", "battlefield")
        + &library(&[("l1", FOREST), ("l2", FOREST)]);
    legal(&state, &begin(TOMB), &["command.objects = [$entered_dungeon_1]"]);
    illegal(&state, &begin(VENTURER));
    let room = "A choose for $door choice 0 = 0;\n";
    let on = begin(MAGE) + RESOLVE + "A activate $door ability printed 2;\n" + room;
    legal(&state, &on, &["A.life = 21"]);
    illegal(&state, &(on + room));
    illegal(&state, room);
}

/// CR 101.4, 608.2c: the engine asks kind by kind for each player in turn, the case answers player by player. An
/// answer no question takes is refused.
#[test]
fn answers_in_another_order_go_to_the_question_that_takes_them() {
    if !have_release() {
        return;
    }
    let mut state = "mana A = { white: 2, colorless: 3 };\n".to_string();
    state += &card("card", "8a29bd35-33ef-4317-9fe5-8aaff5d7d64d", "A", "hand");
    for (seat, own) in [("A", "a"), ("B", "b")] {
        for (n, id) in [("r", RING), ("s", RING), ("b", BEAR), ("g", GIANT)] {
            state += &card(&format!("{own}{n}"), id, seat, "battlefield");
        }
    }
    let kept = |of: [&str; 4]| {
        let picks = of.map(|x| format!("A choose for $card choice 0 = ${x};\n"));
        format!("A cast $card;\n{}", picks.concat())
    };
    let left = "battlefield.objects = [$ag, $ar, $bb, $bs]";
    legal(&state, &kept(["ar", "ag", "bs", "bb"]), &[left]);
    illegal(&state, &kept(["ar", "br", "ag", "ab"]));
}

/// CR 701.25a: the spell itself, named in answer to its own question, ends the cards put into the graveyard, and the
/// next answer is the order of the rest.
#[test]
fn an_object_named_for_its_own_question_ends_the_pick() {
    if !have_release() {
        return;
    }
    let state = "mana A = { blue: 1 };\n".to_string()
        + &card("s", "be668c2d-71ea-4346-8980-1fbf5e4cbed3", "A", "hand")
        + &library(&[("c4", FOREST), ("c3", FOREST), ("c2", FOREST), ("c1", FOREST)]);
    let acts = ["c2", "s", "c3"].map(|x| format!("A choose for $s choice 0 = ${x};\n"));
    let ends = ["A.library.objects = [$c4, $c1, $c3]", "$c2.zone = A.graveyard"];
    legal(&state, &format!("A cast $s;\n{}", acts.concat()), &ends);
}

/// CR 121.2, 702.94a: a list names what asks for the card just drawn to be revealed; an empty one reveals nothing.
#[test]
fn a_list_says_for_what_the_card_just_drawn_is_revealed() {
    if !have_release() {
        return;
    }
    let state = "mana A = { blue: 2, white: 1, colorless: 4 };\n".to_string()
        + &card("src", "b77dfe2a-ebc9-46b0-9134-2ecb2abdd8be", "A", "battlefield")
        + &library(&[("spare", FOREST), ("sub", "d29551ab-e314-4872-9fc5-fe9a442dc8a9")]);
    let draw = |of: &str| {
        format!("A activate $src ability printed 1;\nA choose for $sub choice 0 = [{of}];\n")
    };
    let cast = draw("$sub") + RESOLVE + "A choose for $sub choice 0 = $sub;\n" + RESOLVE;
    legal(&state, &cast, &["$sub.zone = battlefield", "$spare.zone = A.hand"]);
    legal(&state, &draw(""), &["$sub.zone = A.hand", "stack.objects = []"]);
    illegal(&state, &draw("$src"));
}

/// CR 601.2c, 603.3d: one list holds the target of each of two words, in the order of the words.
#[test]
fn one_list_names_a_target_for_each_word() {
    if !have_release() {
        return;
    }
    let state = "mana A = { blue: 1, colorless: 2 };\n".to_string()
        + &card("k", "ae050bc8-f289-4484-a07f-dfe0f0a962dc", "A", "hand")
        + &card("g", GIANT, "A", "battlefield")
        + &card("t", BEAR, "B", "battlefield");
    let swap = |list: &str| {
        format!("A cast $k;\nA choose for $k choice 0 = [{list}];\n{RESOLVE}A choose for $k choice 0 = true;")
    };
    legal(&state, &swap("$g, $t"), &["$g.controller = B", "$t.controller = A"]);
    let (code, out) = run(&state, &swap("$g, $g"));
    assert_ne!(code, Code::Legal, "{out}");
}

/// CR 509.1: with nothing to block with nobody is asked, and naming no blocks says so though the next question is
/// open. CR 508.1g, 702.154a: an empty list enlists nobody.
#[test]
fn an_empty_list_blocks_with_nothing_and_enlists_nobody() {
    if !have_release() {
        return;
    }
    let vandal = "mana A = { red: 1 };\n".to_string()
        + &card("v", "50bebbb9-01b7-4eb6-8efd-307c9bcd2517", "A", "battlefield")
        + &card("r", RING, "B", "battlefield");
    let attack = format!("A attack [$v] at B hold;\n{RESOLVE}B block [];\nA choose for $v choice 0 = $r;");
    legal(&vandal, &attack, &["stack.objects = [$stack_ability_1]"]);
    let enlist = card("s", "0efedec3-b57c-4395-ad72-19d79560c99f", "A", "battlefield") + &card("h", GIANT, "A", "battlefield");
    let none = "A attack [$s] at B hold;\nA choose for $s choice 0 = [];";
    legal(&enlist, none, &["$h.tapped = false", "$s.power = 2"]);
}

/// CR 509.1a: the attacking player declares every block, so a defending player declares none.
#[test]
fn a_player_who_is_not_asked_for_blocks_declares_none() {
    if !have_release() {
        return;
    }
    let state = "mana A = { colorless: 3, red: 2 };\n".to_string()
        + &card("h", "e70cac5e-674e-4df7-94c7-77f8801e3941", "A", "battlefield")
        + &card("b", BEAR, "B", "battlefield");
    let before = format!("A activate $h ability printed 2;\nA attack [$h] at B hold;\n{RESOLVE}");
    illegal(&state, &(before + "B block [$b -> $h];"));
}

/// CR 601.2b, 118.8: `variable x` on a spell with no X is how often its optional cost is paid, once at most.
#[test]
fn a_spell_with_no_x_counts_its_optional_cost() {
    if !have_release() {
        return;
    }
    let mut state = "mana A = { green: 1, colorless: 5 };\n".to_string();
    state += &(card("v", "22a33139-a730-4792-9dd5-2c0f99f96855", "A", "hand") + &card("b", BEAR, "A", "battlefield"));
    for g in ["g0", "g1", "g2"] {
        state += &card(g, GIANT, "A", "graveyard");
    }
    let cast = |of: &str| format!("A cast $v choosing {{ variable x = {of}; }};\n");
    legal(&state, &cast("0"), &["$v.zone = battlefield", "exile.objects = []"]);
    let paid = cast("1; exile = $g0; exile = $g1") + "A choose for $v choice 0 = $b;\n" + RESOLVE;
    legal(&state, &paid, &["exile.objects = [$g0, $g1]", "$b.power = 3", "A.life = 22"]);
    illegal(&state, &cast("2"));
    // Cards that are too small collect no evidence, and pay no other cost (CR 701.59a, 601.2h).
    let small = "mana A = { green: 1, colorless: 5 };\n".to_string()
        + &card("v", "22a33139-a730-4792-9dd5-2c0f99f96855", "A", "hand")
        + &card("g0", BEAR, "A", "graveyard")
        + &card("g1", BEAR, "A", "graveyard");
    illegal(&small, &cast("1; exile = $g0; exile = $g1"));
}

/// CR 508.1e, 603.3d: a question for the targets of an attack trigger is not the one for a band, though both list the
/// attackers by small numbers.
#[test]
fn the_targets_of_an_attack_trigger_are_no_band() {
    if !have_release() {
        return;
    }
    let state = card("d", "060deaff-44d6-4f03-9568-bcb7add80255", "A", "battlefield")
        + &card("one", GIANT, "B", "battlefield");
    let attack = format!("A attack [$d] at B hold;\nA choose for $d choice 0 = [B];\n{RESOLVE}");
    legal(&state, &attack, &["$one.zone = battlefield", "B.life = 16"]);
}

/// CR 608.2d: an answer that names another land leaves the only one of a type unsaid, which is not taken for it.
#[test]
fn a_kind_left_out_of_an_answer_is_not_picked_for_it() {
    if !have_release() {
        return;
    }
    let state = "mana A = { blue: 1, colorless: 2 };\n".to_string()
        + &card("k", "a7be1624-04cc-4ed5-8b05-63b633893dee", "A", "hand")
        + &card("p", "bc71ebf6-2056-41f7-be35-b2e5c34afa99", "A", "battlefield")
        + &card("f", FOREST, "A", "battlefield")
        + &card("g", FOREST, "A", "battlefield")
        + &card("q", "bc71ebf6-2056-41f7-be35-b2e5c34afa99", "B", "battlefield");
    illegal(&state, "A cast $k;\nA choose for $k choice 0 = $f;");
}

/// CR 106.4: three mana of each of two colours, made by one trigger, are two entries, and one spent is off its own.
#[test]
fn mana_made_of_two_colours_is_an_entry_of_each() {
    if !have_release() {
        return;
    }
    let state = card("d", "f743d85f-754e-4e70-9907-af54acb9e8d4", "A", "battlefield")
        + &card("s", "4281a153-665b-44cf-bcff-9cf88c14c2b5", "A", "hand");
    let facts = [
        "A.mana[0].kind = red",
        "A.mana[0].amount = 2",
        "A.mana[1].kind = green",
        "A.mana[1].amount = 3",
    ];
    legal(&state, "A attack [$d] at B;\nA cast $s;", &facts);
}
