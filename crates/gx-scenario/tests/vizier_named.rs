//! Which question an answer of the case is for (`vizier::named`, docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const GIANT: &str = "342199e0-15b6-4824-83da-25caef2592b3";
/// Damage to any target, kicked by two lands sacrificed to another target too; and a copier of it.
const TWO_TARGETS: &str = "f5af6d60-decd-4e04-8841-da2d3000a405";
const COPY_ANY: &str = "8f878efc-850f-43d2-a6fe-5ea8d1dd5afb";
const LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
/// An instant that gives a creature +3/+3, and one that copies a spell.
const GROW: &str = "5748ebf1-24e3-499d-ab7c-c2cebd462a24";
const COPIER: &str = "50c53ae0-51ba-4046-ac74-87c65e688032";
/// Each player keeps three permanents and sacrifices the rest.
const KEEP_THREE: &str = "60e95faf-1496-4298-9588-52b50b05fc6b";
/// Each player keeps creatures with total power 4 or less.
const KEEP_FOUR: &str = "7a3569a0-a55f-40c9-9588-92db35e26567";
/// Gains control of a creature an opponent chooses; it has buyback.
const TAKE_ONE: &str = "23a60803-6b0f-48ee-aa3b-12a3c5fc62cf";
/// Attacks: up to one Equipment to attach, and up to one other attacking creature.
const TWO_WORDS: &str = "b2d597b4-f9ba-44b0-a947-0c2ecda2d308";
/// A creature with disturb: its back face is cast from the graveyard.
const DISTURBED: &str = "13c90d78-cfb1-4d40-a35e-1fd170450b45";
/// "You may tap two untapped creatures you control. When you do, target creature ..." each combat.
const TAP_TWO: &str = "b6e3af71-0d68-4bf0-b886-c29dae15e9ae";
/// Its fourth mode puts up to four target cards from a graveyard on the bottom of the library.
const UP_TO_FOUR: &str = "361b965f-2ce7-49f8-84e7-7325ea0c948d";
/// A creature with "when this enters, choose two" of four modes.
const TWO_MODES: &str = "5c3cbb08-cbe1-42f5-9ac7-e558b85648bb";
/// A creature that lets its controller forage as it enters, to draw a card; and a Food.
const FORAGER: &str = "5bf5739a-6322-4e6e-b41e-e7bdbb11b1ce";
/// Enters with two counters of different kinds from menace, deathtouch and lifelink.
const TWO_OF_THREE: &str = "4afd88fa-f8bb-46d4-9ba7-09419e6f858c";
const FOOD: &str = "10b8d4c7-7553-4d76-b643-d98b80701e13";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_named: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.named\";\ncase = \"named\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str, seat: &str, zone: &str) -> String {
    let there = if zone == "battlefield" {
        format!("controller = {seat}; controlled_since = before_current_turn; ")
    } else {
        String::new()
    };
    format!("card oracle \"{id}\" as ${alias} {{ owner = {seat}; {there}zone = {zone}; }}\n")
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn illegal(state: &str, actions: &str, why: &str) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Illegal, "{why}\n{out}");
}

/// CR 707.10c: a copy whose one legal target is the one it has asks nothing. The case may name
/// that target, once; another object is refused, and so is the same one where two are legal and
/// the engine asked.
#[test]
fn the_only_target_of_a_copy_may_be_named_and_no_other() {
    if !have_release() {
        return;
    }
    let mana = "mana A = { green: 1, white: 1, colorless: 2, red: 2 };\n";
    let alone = format!(
        "{mana}{}{}{}{}",
        card("copy", COPIER, "A", "hand"),
        card("grow", GROW, "A", "hand"),
        card("bear", BEAR, "A", "battlefield"),
        card("land", LAND, "B", "battlefield"),
    );
    let end = "A pass priority;\nB pass priority;\nA pass priority;\nB pass priority;";
    let start = "A cast $grow targeting $bear hold;\nA cast $copy targeting $grow hold;\n\
                 A pass priority;\nB pass priority;\n";
    legal(
        &alone,
        &format!("{start}A choose for $copy choice 0 = $bear;\n{end}"),
        &["$bear.power = 8", "$bear.toughness = 8", "stack.objects = []"],
    );
    for wrong in ["$land", "$grow", "B", "[$bear, $land]"] {
        illegal(
            &alone,
            &format!("{start}A choose for $copy choice 0 = {wrong};\n{end}"),
            wrong,
        );
    }
    illegal(
        &alone,
        &format!(
            "{start}A choose for $copy choice 0 = $bear;\nA choose for $copy choice 0 = $bear;\n{end}"
        ),
        "the copy is spent",
    );
    illegal(
        &alone,
        &format!("{start}B choose for $copy choice 0 = $bear;\n{end}"),
        "it is not B's copy",
    );
    // With a second creature the engine asks, and the answer is given to it.
    let two = format!("{alone}{}", card("giant", GIANT, "B", "battlefield"));
    legal(
        &two,
        &format!("{start}A choose for $copy choice 0 = $giant;\n{end}"),
        &["$bear.power = 5", "$giant.power = 6"],
    );
}

/// CR 707.10c: a copy with two targets, each player one of them. The engine asks about the first and
/// passes over the second, which has nothing else to be; the list has to name what the copy has.
#[test]
fn a_list_for_a_copy_names_the_target_passed_over_too() {
    if !have_release() {
        return;
    }
    let state = format!(
        "turn {{ number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n\
         mana A = {{ red: 1, colorless: 3, blue: 2 }};\n{}{}{}{}",
        card("card", TWO_TARGETS, "A", "hand"),
        card("tw", COPY_ANY, "A", "hand"),
        card("l1", LAND, "A", "battlefield"),
        card("l2", LAND, "A", "battlefield"),
    );
    let go = |list: &str| {
        format!(
            "A cast $card hold choosing {{ mode_group 1 = [mode 2]; sacrifice = $l1; \
             sacrifice = $l2; target_group 1 = [B, A]; }};\nA cast $tw targeting $card;\n\
             A choose for $tw choice 0 = {list};\n\
             A pass priority;\nB pass priority;\nA pass priority;\nB pass priority;"
        )
    };
    legal(&state, &go("[B, A]"), &["A.life = 14", "B.life = 14"]);
    for wrong in ["[B, B]", "[B, $card]", "[B, A, A]"] {
        illegal(&state, &go(wrong), wrong);
    }
}

/// CR 101.4: a player who keeps all they have has nothing to choose, and the case says nothing
/// of them; a player with a choice still has to be answered for.
#[test]
fn a_player_with_nothing_to_choose_is_passed_over() {
    if !have_release() {
        return;
    }
    let state = |b: &str| {
        format!(
            "player C {{ life = 20; }}\nturn {{ number = 2; active = A; phase = precombat_main; \
             step = none; upcoming = [B, C, A]; }}\nmana A = {{ red: 1, white: 1, colorless: 4 }};\n\
             {}{}{b}{}{}{}{}",
            card("spell", KEEP_THREE, "A", "hand"),
            card("b1", BEAR, "B", "battlefield"),
            card("c1", BEAR, "C", "battlefield"),
            card("c2", GIANT, "C", "battlefield"),
            card("c3", LAND, "C", "battlefield"),
            card("c4", LAND, "C", "battlefield"),
        )
    };
    let go = "A cast $spell hold;\nA pass priority;\nB pass priority;\nC pass priority;\n\
              C choose for $spell choice 0 = [$c1, $c2, $c3];";
    legal(
        &state(""),
        go,
        &["$b1.zone = battlefield", "$c2.zone = battlefield", "$c4.zone = C.graveyard"],
    );
    let more: String = ["b2", "b3", "b4"].map(|a| card(a, LAND, "B", "battlefield")).concat();
    illegal(&state(&more), go, "B has a choice of its own");
}

/// CR 601.2b, 702.27a: the engine asks the caster of a begun spell for buyback before the opponent
/// chooses the target; the case says it after, or nothing.
#[test]
fn buyback_is_said_after_the_opponents_target_or_not_at_all() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ white: 3, colorless: 6 }};\n{}{}{}",
        card("spell", TAKE_ONE, "A", "hand"),
        card("bear", BEAR, "B", "battlefield"),
        card("giant", GIANT, "B", "battlefield"),
    );
    let go = |said: &str| {
        format!(
            "A begin_cast $spell;\nB choose for $spell choice 0 = $bear;\n{said}\
             A payment auto;\nA pass priority;\nB pass priority;"
        )
    };
    let yes = "A choose for $spell choice 0 = true;\n";
    let no = "A choose for $spell choice 0 = false;\n";
    for (said, zone) in [("", "graveyard"), (no, "graveyard"), (yes, "hand")] {
        let zone = format!("$spell.zone = A.{zone}");
        legal(&state, &go(said), &[&zone, "$bear.controller = A"]);
    }
    illegal(&state, &go(&yes.repeat(2)), "there is one buyback");
}

/// CR 601.2c, 603.3d: with no Equipment there the first target word is passed over; the case's
/// empty list for it is not the answer to the next word.
#[test]
fn an_empty_list_for_a_word_with_no_candidate_leaves_the_next_open() {
    if !have_release() {
        return;
    }
    let state = format!(
        "turn {{ number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n\
         {}{}",
        card("lead", TWO_WORDS, "A", "battlefield"),
        card("other", BEAR, "A", "battlefield"),
    );
    let go = |said: &str| format!("A attack [$lead, $other] at B hold;\n{said}A pass priority;\nB pass priority;");
    let none = "A choose for $lead choice 0 = [];\n";
    let other = "A choose for $lead choice 1 = $other;\n";
    legal(&state, &go(&format!("{none}{other}")), &["$other.power = 5"]);
    legal(&state, &go(other), &["$other.power = 5"]);
    // An empty list with nothing named after it is the open word's own.
    legal(&state, &go(none), &["$other.power = 2"]);
    illegal(
        &state,
        &go(&format!("{none}{none}{other}")),
        "one word was passed over",
    );
}

/// CR 702.146a, 712.8c: the back face is cast from the graveyard, and only from there.
#[test]
fn a_back_face_with_disturb_is_cast_from_the_graveyard_only() {
    gx_alloc::alone!();
    if !have_release() {
        return;
    }
    let mana = "mana A = { blue: 4, colorless: 6 };\n";
    let gone = format!("{mana}{}", card("c", DISTURBED, "A", "graveyard"));
    legal(&gone, "A cast $c face back;", &[]);
    let held = format!("{mana}{}", card("c", DISTURBED, "A", "hand"));
    illegal(&held, "A cast $c face back;", "the card has no back face to cast");
}

/// CR 701.9b, 608.2d: a discard that takes the only card in hand asks nothing. The case may name that card,
/// also when a card was drawn after it, and not the card drawn.
#[test]
fn the_only_card_discarded_may_be_named_after_a_draw() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 1 }};\n{}{}{}zone A.library bottom_to_top {{ {}{} }}\n",
        card("rummager", "62e86e38-2f8d-4cee-aa7e-4519add79d4d", "A", "battlefield"),
        card("bear", BEAR, "A", "battlefield"),
        card("held", GIANT, "A", "hand"),
        format_args!("card oracle \"{GIANT}\" as $deep; "),
        format_args!("card oracle \"{GIANT}\" as $top;"),
    );
    let go = |name: &str| {
        format!(
            "A activate $rummager ability printed 1 choosing {{ sacrifice = $bear; }};\n\
             A choose for $rummager choice 0 = ${name};"
        )
    };
    let facts = ["$held.zone = A.graveyard", "$top.zone = A.hand"];
    legal(&state, &go("held"), &facts);
    illegal(&state, &go("top"), "the card drawn was not discarded");
}

/// CR 608.2d: a list that ends by itself, since nothing more could be picked, needs no word that
/// it is over, and the next player's picks are theirs. A creature too many is refused.
#[test]
fn a_list_with_nothing_more_to_pick_is_over() {
    if !have_release() {
        return;
    }
    let state = format!(
        "turn {{ number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n\
         mana A = {{ white: 2, colorless: 1 }};\n{}{}{}{}{}",
        card("spell", KEEP_FOUR, "A", "hand"),
        card("a1", BEAR, "A", "battlefield"),
        card("a2", GIANT, "A", "battlefield"),
        card("b1", GIANT, "B", "battlefield"),
        card("b2", BEAR, "B", "battlefield"),
    );
    let picks = |b: &str| {
        format!(
            "A cast $spell;\nA choose for $spell choice 0 = [$a2];\n\
             B choose for $spell choice 0 = [{b}];"
        )
    };
    legal(
        &state,
        &picks("$b1"),
        &[
            "$a1.zone = A.graveyard",
            "$a2.zone = battlefield",
            "$b1.zone = battlefield",
            "$b2.zone = B.graveyard",
        ],
    );
    illegal(&state, &picks("$b1, $b2"), "five power is too much");
}

/// CR 118.12, 603.12: two creatures pay, and a third one named with them is not the target of what follows.
#[test]
fn a_cost_of_two_creatures_takes_no_third() {
    if !have_release() {
        return;
    }
    let state = format!(
        "turn {{ number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n{}{}{}{}",
        card("card", TAP_TWO, "A", "battlefield"),
        card("one", BEAR, "A", "battlefield"),
        card("two", BEAR, "A", "battlefield"),
        card("theirs", BEAR, "B", "battlefield"),
    );
    let pay = |named: &str| {
        format!(
            "A pass priority;\nB pass priority;\nA pass priority;\nB pass priority;\n\
             A choose for $card choice 0 = true;\nA choose for $card choice 0 = [{named}];"
        )
    };
    let tapped = ["$card.tapped = true", "$one.tapped = true"];
    legal(&state, &pay("$card, $one"), &tapped);
    illegal(&state, &pay("$card, $one, $two"), "the ability asks for two");
}

/// CR 601.2c, 602.2b: an ability with up to four targets has no fifth.
#[test]
fn an_ability_takes_no_target_more_than_it_has() {
    if !have_release() {
        return;
    }
    let names = ["g1", "g2", "g3", "g4", "g5"];
    let yard: String = (names.iter())
        .map(|n| card(n, LAND, "A", "graveyard"))
        .collect();
    let bow = card("card", UP_TO_FOUR, "A", "battlefield");
    let state = format!("mana A = {{ green: 1, colorless: 1 }};\n{bow}{yard}");
    let aim = |n: usize| {
        let list = names[..n].join(", $");
        format!(
            "A activate $card ability printed 2 choosing {{ mode_group 1 = [mode 4]; \
             target_group 1 = [${list}]; }};"
        )
    };
    legal(&state, &aim(4), &["$card.tapped = true"]);
    illegal(&state, &aim(5), "a fifth target");
}

/// CR 601.2b, 700.2: "choose two" is not answered with one mode, nor with three.
#[test]
fn one_mode_of_two_is_not_enough() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 2, colorless: 2 }};\n{}{}",
        card("card", TWO_MODES, "A", "hand"),
        card("bear", BEAR, "B", "battlefield"),
    );
    let choose = |modes: &str| format!("A cast $card;\nA choose for $card choice 0 = [{modes}];");
    legal(&state, &choose("2, 3"), &["$card.zone = battlefield"]);
    illegal(&state, &choose("2"), "one mode");
    illegal(&state, &choose("2, 3, 4"), "three modes");
}

/// CR 701.61a, 118.12a: the suite numbers the Food 1 and the three cards 2. The number is the way: with another
/// one, or one that is no way there, the objects named after it do not make the play right.
#[test]
fn the_number_of_a_way_to_forage_is_the_way() {
    if !have_release() {
        return;
    }
    let yard: String = (["g1", "g2", "g3", "g4"].iter())
        .map(|n| card(n, LAND, "A", "graveyard"))
        .collect();
    let state = format!(
        "mana A = {{ green: 1, colorless: 3 }};\n{}{}{yard}zone A.library bottom_to_top {{ card oracle \"{LAND}\" as $l1; }}\n",
        card("card", FORAGER, "A", "hand"),
        card("food", FOOD, "A", "battlefield"),
    );
    let go = |way: u32, named: &str| {
        format!(
            "A cast $card;\nA choose for $card choice 0 = {way};\n\
             A choose for $card choice 0 = {named};"
        )
    };
    let (food, three) = ("$food", "[$g1, $g2, $g3]");
    legal(&state, &go(1, food), &["$g1.zone = A.graveyard"]);
    let gone = ["$food.zone = battlefield", "$g1.zone = exile"];
    legal(&state, &go(2, three), &gone);
    for (way, named) in [(2, food), (3, food), (9, food), (0, food), (1, three), (3, three)] {
        let (code, out) = run(&state, &go(way, named));
        assert_ne!(code, Code::Legal, "{way} with {named}\n{out}");
    }
}

/// CR 614.1c, 614.12a: the suite counts the kinds of counter a permanent may enter with from 0, in the printed
/// order; of one that gets all but one kind it names the kind left out.
#[test]
fn a_kind_of_counter_is_counted_from_0_and_is_the_one_left_out() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ black: 2, colorless: 1 }};\n{}",
        card("card", TWO_OF_THREE, "A", "hand"),
    );
    let go = |n: u32| format!("A cast $card;\nA choose for $card choice 0 = {n};");
    let kinds = ["menace", "deathtouch", "lifelink"];
    for out in 0..3 {
        let facts: Vec<String> = (kinds.iter().enumerate())
            .filter(|&(k, _)| k != out)
            .map(|(_, kind)| format!("$card.counter[\"{kind}\"] = 1"))
            .collect();
        let facts: Vec<&str> = facts.iter().map(String::as_str).collect();
        legal(&state, &go(out as u32), &facts);
    }
    illegal(&state, &go(3), "there is no fourth kind");
}
