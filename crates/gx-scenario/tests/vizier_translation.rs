//! What a case of the outside suite says another way than the engine asks it, one board a cure of
//! `gx-scenario::vizier` (docs/compliance.md#driving): each board is legal and has the facts it names.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const CRAB: &str = "075fd933-689c-4199-85bd-e7994d936145";
const BOLT: &str = "4457ed35-7c10-48c8-9776-456485fdf070";
const ISLAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
const ALTAR: &str = "4d18bcba-a346-445e-a182-6cc30b7e066d";

/// The zones of a row's cards.
const F: &str = "battlefield";
const H: &str = "hand";
const L: &str = "library";
const G: &str = "graveyard";
const X: &str = "exile";

/// A card of player A: its zone, Oracle id, alias and what else the state says of it.
type Card = (&'static str, &'static str, &'static str, &'static str);
/// What the board shows, player A's mana, the cards, the actions and the facts afterwards.
type Row = (
    &'static str,
    &'static str,
    &'static [Card],
    &'static str,
    &'static [&'static str],
);

fn play(turn: &str, mana: &str, cards: &[Card], actions: &str) -> (Code, String) {
    let cards: String = (cards.iter())
        .map(|(zone, id, alias, more)| {
            let by = if *zone == F { "controller = A; " } else { "" };
            format!("card oracle \"{id}\" as ${alias} {{ owner = A; {by}zone = {zone}; {more}}}\n")
        })
        .collect();
    let src = format!(
        "compliance = 5;\nid = \"gx.translation\";\ncase = \"translation\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{turn}mana A = {{ {mana} }};\n{cards}}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn check(rows: &[Row]) {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    for (what, mana, cards, actions, facts) in rows {
        let (code, out) = play("", mana, cards, actions);
        assert_eq!(code, Code::Legal, "{what}: {out}");
        for fact in *facts {
            assert!(
                out.contains(&format!("{fact};\n")),
                "{what}: {fact} missing:\n{out}"
            );
        }
    }
}

#[test]
fn the_way_an_equip_or_a_shard_is_paid_is_told_by_its_number_or_by_what_can_be_paid() {
    check(&[
        (
            "the third number is the equip paid with a card",
            "colorless: 3",
            &[
                (F, "01ab7724-1967-4da6-aebd-3729983d6a0e", "gear", ""),
                (F, CRAB, "crab", ""),
                (H, FOREST, "held", ""),
            ],
            "A activate $gear ability printed 3 choosing { target_group 1 = [$crab]; discard = $held; };",
            &[
                "$held.zone = A.graveyard",
                "$crab.power = 3",
                "A.mana[0].amount = 3",
            ],
        ),
        (
            "the second number is the one paid with mana",
            "colorless: 3",
            &[
                (F, "01ab7724-1967-4da6-aebd-3729983d6a0e", "gear", ""),
                (F, CRAB, "crab", ""),
                (H, FOREST, "held", ""),
            ],
            "A activate $gear ability printed 2 targeting $crab;",
            &["$held.zone = A.hand", "$crab.power = 3"],
        ),
        (
            "one number for both, with the red mana there is",
            "red: 1",
            &[(F, "db81c783-a622-41e1-9dd6-47fab1d76967", "shard", "")],
            "A activate $shard ability printed 1 targeting B;",
            &["B.life = 19", "$shard.tapped = true"],
        ),
    ]);
}

#[test]
fn attach_and_unattach_are_two_numbers() {
    check(&[(
        "unattached again",
        "colorless: 6",
        &[
            (F, "e49c4d9a-6413-440f-ba5b-396fea6c03d9", "sling", ""),
            (F, CRAB, "crab", ""),
        ],
        "A activate $sling ability printed 3 targeting $crab; \
             A activate $sling ability printed 4;",
        &["$crab.power = 1", "A.mana[0].amount = 2"],
    )]);
}

#[test]
fn a_copy_that_keeps_an_ability_has_it_under_the_number_of_its_own_card() {
    check(&[(
        "twice",
        "blue: 1, colorless: 9",
        &[
            (F, "c14bcef2-6d49-4430-86d0-e5a87ba442d9", "shape", ""),
            (G, BEAR, "bear", ""),
            (G, CRAB, "crab", ""),
        ],
        "A activate $shape ability printed 2 choosing { variable x = 2; target_group 1 = [$bear]; }; \
             A activate $shape ability printed 2 choosing { variable x = 4; target_group 1 = [$crab]; };",
        &[],
    )]);
}

#[test]
fn each_permanent_gets_one_more_time_counter_or_loses_one_in_the_words_of_the_case() {
    check(&[(
        "no, one fewer, one more",
        "colorless: 1, blue: 1",
        &[
            (L, FOREST, "drawn", ""),
            (H, "5207621d-aecf-40ae-8108-2bd571e3a427", "travel", ""),
            (F, FOREST, "first", "counters = {\"time\": 4};"),
            (F, FOREST, "second", "counters = {\"time\": 4};"),
            (F, FOREST, "third", "counters = {\"time\": 4};"),
        ],
        "A cast $travel; \
             A choose for $travel choice 0 = false; \
             A choose for $travel choice 0 = true; \
             A choose for $travel choice 0 = false; \
             A choose for $travel choice 0 = true; \
             A choose for $travel choice 0 = true;",
        &[
            "$first.counter[\"time\"] = 4",
            "$second.counter[\"time\"] = 3",
            "$third.counter[\"time\"] = 5",
        ],
    )]);
}

#[test]
fn of_two_effects_on_an_entering_land_its_own_text_is_the_first_number() {
    check(&[
        (
            "own first, untapped",
            "",
            &[
                (F, "4306938b-c0db-4e63-a4fb-61628e5ff41f", "gate", ""),
                (H, "361f534b-39d1-4421-b5a8-d3813c62f86d", "land", ""),
            ],
            "A play $land; \
             A choose for $land choice 0 = 1;",
            &["$land.tapped = false"],
        ),
        (
            "own last, tapped",
            "",
            &[
                (F, "4306938b-c0db-4e63-a4fb-61628e5ff41f", "gate", ""),
                (H, "361f534b-39d1-4421-b5a8-d3813c62f86d", "land", ""),
            ],
            "A play $land; \
             A choose for $land choice 0 = 2;",
            &["$land.tapped = true"],
        ),
    ]);
}

#[test]
fn damage_taken_on_by_a_player_is_accepted_with_an_empty_list_and_declined_with_a_cancel() {
    check(&[
        (
            "taken",
            "red: 1, colorless: 2",
            &[(H, "c6ca1f21-3aaf-4a5e-938e-7daed67a9d6e", "beast", "")],
            "A cast $beast; \
             B choose for $beast choice 0 = [];",
            &["B.life = 15", "$beast.zone = A.graveyard"],
        ),
        (
            "declined",
            "red: 1, colorless: 2",
            &[(H, "c6ca1f21-3aaf-4a5e-938e-7daed67a9d6e", "beast", "")],
            "A cast $beast; \
             B cancel decision;",
            &["B.life = 20", "$beast.zone = battlefield"],
        ),
    ]);
}

#[test]
fn targets_for_several_words_are_named_in_one_list() {
    check(&[
        (
            "one of the words",
            "black: 1, colorless: 2",
            &[
                (H, "7ea1b0e8-a577-47e2-b4cb-a6ca973742d0", "spell", ""),
                (G, BEAR, "green", ""),
                (G, "32c10a3e-85b0-49af-9b23-81d0b7e407df", "other", ""),
            ],
            "A cast $spell choosing { target_group 1 = [$green]; };",
            &["$green.zone = A.hand", "$other.zone = A.graveyard"],
        ),
        (
            "the card of two colours is saved for the word that is left",
            "black: 1, colorless: 2",
            &[
                (H, "7ea1b0e8-a577-47e2-b4cb-a6ca973742d0", "spell", ""),
                (G, BEAR, "green", ""),
                (G, "0109432d-5a2a-456f-ad39-b75cb4c73420", "both", ""),
            ],
            "A cast $spell choosing { target_group 1 = [$green, $both]; };",
            &["$both.zone = A.hand", "$green.zone = A.hand"],
        ),
    ]);
}

#[test]
fn what_a_mana_ability_triggered_is_over_before_the_case_answers_it() {
    check(&[(
        "the counter",
        "",
        &[
            (F, "dc5c4a38-a415-466a-a7ea-dc04eee7f691", "beetle", ""),
            (F, ALTAR, "altar", ""),
            (F, CRAB, "crab", ""),
        ],
        "A activate $altar ability printed 1 choosing { sacrifice = $crab; }; \
             A choose for $beetle choice 0 = true;",
        &["$beetle.counter[\"+1/+1\"] = 1", "A.mana[0].amount = 2"],
    )]);
}

#[test]
fn a_number_the_engine_counts_itself_is_checked() {
    check(&[(
        "half of nine, rounded up",
        "",
        &[(F, "81d6b42e-9c41-4d1e-bd28-4662e1fde572", "evil", "")],
        "A activate $evil ability printed 1 choosing { variable x = 10; };",
        &["A.life = 10", "$evil.power = 4"],
    )]);
}

#[test]
fn modes_named_past_the_one_free_are_the_kicked_ones() {
    check(&[(
        "two modes",
        "green: 2, colorless: 3",
        &[
            (H, "a5e28749-18ea-4a2b-b7d9-905cf2913d4e", "spell", ""),
            (F, CRAB, "crab", ""),
        ],
        "A cast $spell choosing { mode_group 1 = [mode 1, mode 2]; target_group 1 = [$crab]; target_group 2 = [A]; };",
        &["$crab.counter[\"+1/+1\"] = 2", "A.life = 23"],
    )]);
}

#[test]
fn creatures_named_for_teamwork_are_tapped_for_it() {
    check(&[(
        "both",
        "colorless: 2, white: 1",
        &[
            (F, "1e3e1916-bb82-481e-9b10-225504ef06b3", "target", ""),
            (H, "8025313d-048d-4a43-bc01-22398939a7e7", "spell", ""),
            (L, FOREST, "drawn", ""),
            (F, BEAR, "one", ""),
            (F, BEAR, "two", ""),
        ],
        "A cast $spell choosing { choice 0 = true; sacrifice = $one; sacrifice = $two; target_group 1 = [$target]; };",
        &["$one.tapped = true", "$two.tapped = true"],
    )]);
}

#[test]
fn a_card_type_is_chosen_by_its_name() {
    check(&[(
        "creature",
        "white: 2, blue: 2, black: 2, red: 2, green: 2",
        &[
            (H, "0be157fa-b2d3-415e-acb0-173fd1603fde", "spell", ""),
            (L, ISLAND, "deep", ""),
            (L, BEAR, "b1", ""),
            (L, BOLT, "bolt", ""),
            (L, CRAB, "b2", ""),
            (L, FOREST, "land", ""),
        ],
        "A cast $spell; \
             A choose for $spell choice 0 = creature;",
        &[
            "$b2.zone = A.hand",
            "$bolt.zone = A.graveyard",
            "$land.zone = A.graveyard",
        ],
    )]);
}

#[test]
fn a_card_is_cast_from_exile_by_its_own_permission() {
    check(&[(
        "own text",
        "blue: 2, colorless: 2",
        &[(X, "a990e744-bfc4-435d-aef6-6256ac10f5a6", "card", "")],
        "A cast $card;",
        &["$card.zone = battlefield"],
    )]);
}

#[test]
fn a_player_has_had_the_turns_up_to_the_one_the_state_is_in() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // Castable from its owner's fourth turn on: with two players that is turn 7.
    let bird = [(H, "b91b65b3-b35c-460e-a49b-333000a9a519", "bird", "")];
    for (number, castable) in [(5, false), (7, true)] {
        let turn = format!(
            "turn {{ number = {number}; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n"
        );
        let (code, out) = play(&turn, "white: 2", &bird, "A cast $bird;");
        assert_eq!(code == Code::Legal, castable, "turn {number}: {out}");
    }
}

#[test]
fn what_no_cost_or_word_takes_is_illegal() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // (what, mana, cards, actions): the number is not half the life, the X may not be 0, no word takes the card.
    let rows: [(&str, &str, &[Card], &str); 3] = [
        (
            "nine for half of twenty",
            "",
            &[(F, "81d6b42e-9c41-4d1e-bd28-4662e1fde572", "evil", "")],
            "A activate $evil ability printed 1 choosing { variable x = 9; };",
        ),
        (
            "an X of 0 where it cannot be",
            "green: 1, colorless: 1",
            &[(F, "126e9140-2c05-4c00-8b01-5653456c736a", "land", "")],
            "A activate $land ability printed 3 choosing { variable x = 0; };",
        ),
        (
            "a card without a colour",
            "black: 1, colorless: 2",
            &[
                (H, "7ea1b0e8-a577-47e2-b4cb-a6ca973742d0", "spell", ""),
                (G, FOREST, "land", ""),
                (G, BEAR, "bear", ""),
            ],
            "A cast $spell choosing { target_group 1 = [$land]; };",
        ),
    ];
    for (what, mana, cards, actions) in rows {
        let (code, out) = play("", mana, cards, actions);
        assert_eq!(code, Code::Illegal, "{what}: {out}");
    }
}

/// A board with its state in the case's own words: each `<name>` is that card's Oracle id.
fn board(what: &str, state: &str, actions: &str, facts: &[&str]) {
    const IDS: [(&str, &str); 36] = [
        ("bear", BEAR),
        ("forest", FOREST),
        ("island", ISLAND),
        ("crab", CRAB),
        ("shock", "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d"),
        ("march", "4d8afa5c-cef3-4e67-bd4c-ebd5c68b96a7"),
        ("scry3", "04b35e95-2963-4a0a-bd1c-d516cda2dd37"),
        ("mill3", "899415fd-4164-42a5-a0c7-eef1967c5ec5"),
        ("hydra", "2d7e00b6-12f0-4b03-82a6-50e3d1b5395e"),
        ("scorpion", "2f57a220-9f64-4143-979a-d6aaf63d49b2"),
        ("mace", "1ea3ba2d-e88f-4879-92f2-681637094b45"),
        ("module", "af42079b-a3c0-448c-9bb2-b915252e87a9"),
        ("mover", "3f03d0e6-c7c0-484c-bb65-b8cbf0bd802b"),
        ("namer", "9a1412db-45ad-46ea-8f12-a85d203113d8"),
        ("delve", "8d7ce7b5-2e56-4060-9406-f700ce1fbb7d"),
        ("symmetry", "6dfb50d7-359b-4644-90e3-7ecdacee7c12"),
        ("walker", "7256b03e-4fd5-4a0a-9b20-7b88870edfec"),
        ("seller", "ebbe5d82-a7a4-4f4b-b038-095021d9a6a8"),
        ("horse", "29233aa4-3fa0-4074-ad0f-c8e7101052f3"),
        ("ward", "0fe4767b-2023-49fc-bc93-b73b43f70b76"),
        ("guard", "8137e765-4df9-469f-a527-dee91d58fb7e"),
        ("giant", "f1052b21-ba96-499f-b9e6-9dba4ed82e1e"),
        ("turtle", "f84c30e7-2ea8-43ff-9356-1f907558cfd9"),
        ("shaman", "a1e71473-3eba-4d29-87e2-7f14acab2ccd"),
        ("sigil", "76ee013d-5293-4432-b425-649a2e82bd74"),
        ("forager", "5bf5739a-6322-4e6e-b41e-e7bdbb11b1ce"),
        ("sword", "9cc52afb-9788-46f6-9f9b-347513f8a64f"),
        ("evangel", "99eb572b-85b1-4d78-aea8-4400a5b7e508"),
        ("escape", "c95bedcc-911f-4c0f-a148-1cf5787e82bd"),
        ("bauble", "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24"),
        ("box", "8110f15d-82db-4299-a959-09c22475daec"),
        ("watchers", "9ac46f46-3099-4ad9-ae58-bf25d7270e87"),
        ("clock", "c68faebc-b2cd-461b-b93e-e1fcd4816810"),
        ("yearling", "a322ad80-e64b-4e9a-b542-3a036dc14d28"),
        ("ingot", "a2529491-7389-4cfa-92d2-145eda779603"),
        ("mountain", "a3fb7228-e76b-4e96-a40e-20b5fed75685"),
    ];
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let mut state = state
        .replace("A:", "owner = A; controller = A; zone = battlefield;")
        .replace("B:", "owner = B; controller = B; zone = battlefield;");
    for (name, id) in IDS {
        state = state.replace(&format!("<{name}>"), &format!("card oracle \"{id}\""));
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.board\";\ncase = \"board\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{what}: {out}");
    for fact in facts {
        let line = format!("{fact};\n");
        assert!(out.contains(&line), "{what}: {fact} missing:\n{out}");
    }
}

#[test]
fn the_name_of_a_card_that_left_with_its_player_is_not_given_to_an_equal_card() {
    board(
        "the equal card is under its own name",
        "player A {} player B {} player C {}
         mana A = { black: 2, red: 1, colorless: 1 };
         <march> as $march { owner = A; zone = hand; }
         <shock> as $shock { owner = A; zone = hand; }
         <bear> as $host { owner = C; controller = C; zone = battlefield; }
         <bear> as $other { B: }",
        "A cast $march targeting $host; C concede; A pass priority; B pass priority;
         A cast $shock targeting $other;",
        &["$other.zone = B.graveyard"],
    );
}

#[test]
fn a_library_changes_once_for_a_scry_and_once_for_a_card_shuffled_back_into_it() {
    board(
        "a scry that puts one card on the bottom and keeps the order of two",
        "mana A = { green: 1 };
         <scry3> as $look { owner = A; zone = hand; }
         zone A.library bottom_to_top { <forest> as $e; <island> as $d; <forest> as $c; <island> as $b; <bear> as $a; }",
        "A cast $look; A choose for $look choice 0 = ordered [$b]; A choose for $look choice 0 = $a;
         A choose for $look choice 0 = false;",
        &["A.library.identity_epoch = 1"],
    );
    board(
        "a milled card that is shuffled into its library",
        "mana A = { black: 1, colorless: 2 };
         <mill3> as $mill { owner = A; zone = hand; }
         zone A.library bottom_to_top { <forest> as $b; <forest> as $a; <hydra> as $hydra; }",
        "A cast $mill;",
        &["A.library.identity_epoch = 1"],
    );
}

#[test]
fn a_quoted_ability_takes_a_number_before_the_only_one_to_activate() {
    board(
        "three numbers, two lines",
        "mana A = { colorless: 4 };
         <mace> as $mace { A: }
         <crab> as $crab { A: }",
        "A activate $mace ability printed 3 targeting $crab;",
        &["A.mana[0].amount = 1"],
    );
}

#[test]
fn two_statics_that_we_keep_as_one_are_two_numbers() {
    board(
        "the third number is the ability that adds a counter",
        "<walker> as $walker { A: counters = { \"loyalty\": 3 }; }",
        "A activate $walker ability printed 3; A choose for $walker choice 0 = 1;",
        &["$walker.counter[\"loyalty\"] = 4"],
    );
}

#[test]
fn the_only_kind_of_counter_there_is_to_choose_is_named_with_no_question() {
    board(
        "beside a creature with counters of its own",
        "mana A = { blue: 1 };
         <mover> as $mover { A: tapped = true; counters = { \"-1/-1\": 2 }; }
         <crab> as $crab { A: counters = { \"+1/+1\": 1, \"shield\": 1 }; }
         <bear> as $bear { B: counters = { \"charge\": 1 }; }",
        "A activate $mover ability printed 2 choosing { target_group 1 = [$bear]; target_group 2 = [$crab]; };
         A choose for $mover choice 0 = charge;",
        &["$crab.counter[\"charge\"] = 1"],
    );
    board(
        "while a payment for the trigger is open",
        "mana A = { colorless: 4 };
         <module> as $module { A: }
         <forest> as $land { A: counters = { \"+1/+1\": 2 }; }",
        "A activate $module ability printed 2 targeting $land; A choose for $module choice 0 = \"+1/+1\";
         A payment auto;",
        &["$land.counter[\"+1/+1\"] = 3", "$created_token_1.zone = battlefield"],
    );
}

#[test]
fn a_card_name_of_one_word_is_a_name_without_quotes() {
    board(
        "a card that is in the library",
        "mana A = { black: 1 };
         <namer> as $namer { owner = A; zone = hand; }
         zone A.library bottom_to_top { <forest> as $rest; <island> as $named; <bear> as $f; <bear> as $e; <bear> as $d; <bear> as $c; <bear> as $b; <bear> as $a; }",
        "A cast $namer; A choose for $namer choice 0 = Island;",
        &["$named.zone = A.hand", "$rest.zone = A.library"],
    );
}

#[test]
fn a_list_of_the_one_card_left_for_the_bottom_or_of_cards_shuffled_in_answers_nothing() {
    board(
        "one card for the bottom",
        "mana A = { green: 1, colorless: 2 };
         <delve> as $delve { owner = A; zone = hand; }
         zone A.library bottom_to_top { <forest> as $deep; <shock> as $rest; <bear> as $kept; }",
        "A cast $delve; A choose for $delve choice 0 = [$rest];",
        &["$kept.zone = A.hand", "A.library.objects = [$rest, $deep]"],
    );
    board(
        "a hand shuffled into the library",
        "mana A = { blue: 1, colorless: 2 };
         <clock> as $clock { A: counters = { \"hour\": 11 }; }
         <forest> as $b { owner = A; zone = hand; }
         <island> as $a { owner = A; zone = hand; }
         zone A.library bottom_to_top { <bear> as $l1; <bear> as $l2; <bear> as $l3; <bear> as $l4; <bear> as $l5; <bear> as $l6; }",
        "A activate $clock ability printed 2; A choose for $clock choice 0 = ordered [$a, $b];",
        &["$clock.zone = exile", "A.cards_drawn = 7"],
    );
    if gx_front::ogram::default_dir().is_some() {
        let (code, out) = play(
            "",
            "blue: 1, colorless: 2",
            &[
                (
                    F,
                    "c68faebc-b2cd-461b-b93e-e1fcd4816810",
                    "clock",
                    "counters = { \"hour\": 11 }; ",
                ),
                (H, FOREST, "b", ""),
                (H, ISLAND, "a", ""),
                (F, BEAR, "on_field", ""),
                (L, BEAR, "l1", ""),
                (L, BEAR, "l2", ""),
                (L, BEAR, "l3", ""),
                (L, BEAR, "l4", ""),
                (L, BEAR, "l5", ""),
                (L, BEAR, "l6", ""),
            ],
            "A activate $clock ability printed 2; A choose for $clock choice 0 = ordered [$a, $on_field];",
        );
        assert_ne!(
            code,
            Code::Legal,
            "card not shuffled into the library must not be accepted: {out}"
        );
    }
}

#[test]
fn a_card_kept_for_each_of_two_searches_is_no_order_of_a_library() {
    board(
        "both find a card",
        "mana A = { black: 1 };
         <symmetry> as $both { owner = A; zone = hand; }
         zone A.library bottom_to_top { <bear> as $mine; <forest> as $m; }
         zone B.library bottom_to_top { <crab> as $theirs; <forest> as $t; }",
        "A cast $both targeting A, B; A choose for $both choice 0 = $mine; B choose for $both choice 0 = $theirs;",
        &["A.library.objects = [$m, $mine]", "B.library.objects = [$t, $theirs]"],
    );
}

#[test]
fn one_list_names_a_target_for_each_of_two_words() {
    board(
        "a player and a creature",
        "<seller> as $seller { A: }
         <horse> as $horse { A: }
         <bear> as $guard { B: }",
        "A attack [$seller] at B hold; A pass priority; B pass priority; B block [$guard -> $seller];
         A choose for $seller choice 0 = 2; A choose for $seller choice 0 = [B, $horse];
         A pass priority; B pass priority;",
        &["$horse.controller = B"],
    );
}

#[test]
fn what_a_shield_takes_of_one_damage_is_numbered_before_leaving_it() {
    board(
        "the first of two that deal damage at once",
        "mana A = { white: 2, colorless: 2 };
         <turtle> as $turtle { A: }
         <scorpion> as $first { B: }
         <yearling> as $second { B: }
         <ward> as $ward { owner = A; zone = hand; }",
        "A cast $ward targeting $turtle; A attack [$turtle] at B hold;
         B block [$first -> $turtle, $second -> $turtle];
         A activate $ward ability printed 2 targeting B hold;
         A pass priority; B pass priority; A pass priority; B pass priority;
         A choose for $ward choice 0 = 1;",
        &["B.life = 19", "$turtle.zone = battlefield"],
    );
}

#[test]
fn an_effect_of_an_ability_is_named_by_its_source_that_is_still_there() {
    board(
        "two that take the damage of one attacker",
        "turn { number = 2; active = B; phase = precombat_main; step = none; upcoming = [A, B]; }
         <guard> as $guard { A: }
         <giant> as $giant { A: }
         <bear> as $attacker { B: }",
        "B pass priority; A activate $guard ability printed 1; B attack [$attacker] at A;
         A choose for $guard choice 0 = 1;",
        &["$guard.damage = 2", "$giant.damage = 0"],
    );
}

#[test]
fn an_empty_list_takes_on_a_payment_that_takes_no_object() {
    board(
        "three mana for the card in the graveyard",
        "mana A = {};
         <shaman> as $shaman { owner = A; zone = graveyard; }
         <bear> as $bear { A: }
         <mountain> as $m1 { A: } <mountain> as $m2 { A: } <mountain> as $m3 { A: }",
        "A attack [$bear] at B; A choose for $shaman choice 0 = [];",
        &["$shaman.zone = A.hand", "$m1.tapped = true", "$m3.tapped = true"],
    );
}

#[test]
fn target_words_that_an_activation_leaves_out_are_closed() {
    board(
        "neither of two",
        "mana A = { green: 1, colorless: 2 };
         <sigil> as $sigil { A: }
         <bear> as $c { owner = A; zone = graveyard; }
         <forest> as $l { owner = A; zone = graveyard; }
         <shock> as $i { owner = A; zone = graveyard; }
         <ingot> as $a { owner = A; zone = graveyard; }",
        "A activate $sigil ability printed 2 hold choosing { target_group 1 = []; target_group 2 = []; };
         A pass priority; B pass priority;",
        &["$sigil.zone = A.graveyard", "$c.zone = A.graveyard", "$l.zone = A.graveyard"],
    );
}

#[test]
fn neither_way_to_forage_is_the_third_number_with_nothing_to_forage() {
    board(
        "nothing is asked",
        "mana A = { green: 1, colorless: 3 };
         <forager> as $forager { owner = A; zone = hand; }",
        "A cast $forager; A choose for $forager choice 0 = 3;",
        &["$forager.zone = battlefield", "A.cards_drawn = 0"],
    );
}

#[test]
fn the_only_token_an_instruction_made_is_number_one() {
    board(
        "the token the Equipment is attached to",
        "mana A = { white: 1, colorless: 3 };
         <sword> as $sword { owner = A; zone = hand; }
         <crab> as $crab { A: }",
        "A cast $sword; A choose for $sword choice 0 = 1;",
        &["$created_token_1.power = 3"],
    );
}

#[test]
fn the_creatures_named_say_how_many_any_number_is() {
    board(
        "one beside the source",
        "<evangel> as $evangel { A: }
         <bear> as $given { A: }
         <bear> as $kept { A: }",
        "A activate $evangel ability printed 1 choosing { sacrifice = $given; };",
        &["$given.zone = A.graveyard", "$kept.zone = battlefield", "$created_token_2.zone = battlefield"],
    );
}

#[test]
fn the_cost_of_an_escape_is_paid_after_one_of_one_or_two_targets() {
    board(
        "one target",
        "mana A = { colorless: 2, blue: 1, red: 1 };
         <escape> as $run { owner = A; zone = graveyard; }
         <bauble> as $a { owner = A; zone = graveyard; }
         <bauble> as $b { owner = A; zone = graveyard; }
         <bauble> as $c { owner = A; zone = graveyard; }
         <bauble> as $d { owner = A; zone = graveyard; }
         <bear> as $bear { A: } <crab> as $crab { A: }",
        "A cast $run choosing { target_group 1 = [$bear]; exile = $a; exile = $b; exile = $c; exile = $d; };",
        &["$a.zone = exile", "$d.zone = exile", "$bear.zone = battlefield"],
    );
}

#[test]
fn a_question_with_one_answer_at_the_end_of_a_case_is_answered() {
    board(
        "the one card looked at is exiled",
        "mana A = { white: 1 };
         <box> as $box { A: }
         zone A.library bottom_to_top { <forest> as $deep; <bear> as $top; }",
        "A activate $box ability printed 1;",
        &["$top.zone = exile"],
    );
    board(
        "two cards of two are kept",
        "<watchers> as $watchers { A: }
         <bear> as $b { owner = B; zone = graveyard; }
         <crab> as $c { owner = B; zone = graveyard; }",
        "A activate $watchers ability printed 1;",
        &["$b.zone = B.graveyard", "stack.objects = []"],
    );
}

#[test]
fn two_target_lists_leave_an_open_word_for_the_next_list() {
    check(&[(
        "two lists for one up-to-two target word",
        "white: 1, colorless: 2",
        &[
            (H, "07a8ca73-9890-4c87-8b39-fd9eaea5ef45", "etb", ""),
            (F, CRAB, "sac", ""),
            (F, BEAR, "one", ""),
            (F, BEAR, "two", ""),
        ],
        "A cast $etb; \
         A choose for $etb choice 0 = true; \
         A choose for $etb choice 0 = [$sac]; \
         A choose for $etb choice 0 = [$one]; \
         A choose for $etb choice 0 = [$two]; \
         A pass priority; \
         B pass priority;",
        &[
            "$sac.zone = A.graveyard",
            "$one.counter[\"+1/+1\"] = 1",
            "$two.counter[\"+1/+1\"] = 1",
        ],
    )]);
}

#[test]
fn a_concession_does_not_clear_an_unasked_copy_answer() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.concede\";\ncase = \"concede\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\n\
         state {{\n\
           player A {{}} player B {{}} player C {{}}\n\
           mana A = {{ green: 1, blue: 2 }};\n\
           card oracle \"{BEAR}\" as $bear {{ owner = A; controller = A; zone = battlefield; }}\n\
           card oracle \"5748ebf1-24e3-499d-ab7c-c2cebd462a24\" as $pump {{ owner = A; zone = hand; }}\n\
           card oracle \"8f878efc-850f-43d2-a6fe-5ea8d1dd5afb\" as $copy {{ owner = A; zone = hand; }}\n\
         }}\n\
         actions {{\n\
           A cast $pump targeting $bear hold;\n\
           A cast $copy targeting $pump hold;\n\
           A pass priority;\n\
           B pass priority;\n\
           C pass priority;\n\
           C concede;\n\
           A cancel decision;\n\
           A pass priority;\n\
           B pass priority;\n\
           A pass priority;\n\
           B pass priority;\n\
         }}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$bear.power = 8;\n"), "{out}");
}

#[test]
fn either_colour_mana_for_each_counts_the_first_colour_by_number() {
    check(&[(
        "one black and one green for two destroyed permanents",
        "black: 1, green: 1, colorless: 2",
        &[
            (H, "15e5136e-ed15-49a8-b027-e09436673fb4", "sweep", ""),
            (F, BEAR, "one", ""),
            (F, BEAR, "two", ""),
        ],
        "A cast $sweep; \
         A choose for $sweep choice 0 = 2;",
        &[
            "$one.zone = A.graveyard",
            "$two.zone = A.graveyard",
            "A.mana[0].kind = black",
            "A.mana[0].amount = 1",
            "A.mana[1].kind = green",
            "A.mana[1].amount = 1",
        ],
    )]);
}

#[test]
fn a_single_defender_in_a_list_answers_whom_a_token_attacks() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.oneplayer\";\ncase = \"oneplayer\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\n\
         state {{\n\
           player A {{}} player B {{}} player C {{}}\n\
           mana A = {{ blue: 1, red: 1 }};\n\
           card oracle \"09038989-3c1f-4426-a150-e0a9374f34c3\" as $myriad {{ owner = A; zone = hand; }}\n\
           card oracle \"{BEAR}\" as $bear {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; }}\n\
         }}\n\
         actions {{\n\
           A cast $myriad targeting $bear;\n\
           A attack [$bear] at B hold;\n\
           A pass priority;\n\
           B pass priority;\n\
           C pass priority;\n\
           A choose for $bear choice 0 = [C];\n\
         }}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$created_token_1.zone = battlefield;\n"), "{out}");
}

#[test]
fn a_held_cast_defers_its_object_cost_past_the_mana_window() {
    check(&[(
        "sacrifice paid after mana on a held cast",
        "black: 1, red: 1",
        &[
            (H, "0f81064d-01cd-4a61-8aea-2544e4d14b70", "burn", ""),
            (F, FOREST, "forest", ""),
            (F, CRAB, "sac", ""),
            (F, BEAR, "foe", ""),
        ],
        "A cast $burn hold choosing { sacrifice = $sac; }; \
         A payment auto; \
         A pass priority; \
         B pass priority;",
        &["$sac.zone = A.graveyard", "$foe.zone = A.graveyard"],
    )]);
}

#[test]
fn opening_hand_actions_close_after_the_chosen_subset() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let library = |seat: &str| {
        let cards: Vec<String> = (0..6)
            .map(|i| format!("card oracle \"{FOREST}\" as ${}{i};", seat.to_lowercase()))
            .collect();
        format!("zone {seat}.library bottom_to_top {{ {} }}\n", cards.join(" "))
    };
    let src = format!(
        "compliance = 5;\nid = \"gx.opening\";\ncase = \"opening\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\n\
         state {{\n\
           turn {{ number = 1; active = A; phase = beginning; step = untap; upcoming = [B, A]; }}\n\
           priority {{ available = false; }}\n\
           card oracle \"89215e6d-ebe7-4eb0-9999-11ee2e6eb1d2\" as $d1 {{ owner = A; zone = hand; }}\n\
           card oracle \"89215e6d-ebe7-4eb0-9999-11ee2e6eb1d2\" as $d2 {{ owner = A; zone = hand; }}\n\
           {}{}\
         }}\n\
         actions {{\n\
           A keep opening_hand;\n\
           B keep opening_hand;\n\
           A choose for $d1 choice 0 = [$d1];\n\
           A pass priority;\n\
           B pass priority;\n\
           A choose for $d1 choice 0 = [$a2];\n\
         }}\n",
        library("A"),
        library("B"),
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$a2.zone = A.library;\n"), "{out}");
    assert!(out.contains("$a3.zone = exile;\n"), "{out}");
}

#[test]
fn an_empty_list_before_a_required_target_is_skipped_as_unasked() {
    check(&[(
        "empty list before the real target",
        "red: 1, colorless: 2",
        &[
            (H, "0d996788-7193-45cd-bc6d-0f470521d1ca", "etb", ""),
            (F, BEAR, "bear", ""),
        ],
        "A cast $etb; \
         A choose for $etb choice 0 = []; \
         A choose for $etb choice 0 = [$bear]; \
         A pass priority; \
         B pass priority;",
        &["$bear.power = 4"],
    )]);
}

#[test]
fn a_copy_with_only_one_legal_target_accepts_cancel_at_priority() {
    check(&[(
        "cancel keeps the sole target of the copy",
        "green: 1, blue: 2",
        &[
            (F, BEAR, "bear", ""),
            (H, "5748ebf1-24e3-499d-ab7c-c2cebd462a24", "pump", ""),
            (H, "8f878efc-850f-43d2-a6fe-5ea8d1dd5afb", "copy", ""),
        ],
        "A cast $pump targeting $bear hold; \
         A cast $copy targeting $pump hold; \
         A pass priority; \
         B pass priority; \
         A cancel decision; \
         A pass priority; \
         B pass priority; \
         A pass priority; \
         B pass priority;",
        &["$bear.power = 8"],
    )]);
}

#[test]
fn a_split_card_cast_with_granted_flashback_uses_its_permitted_face() {
    check(&[(
        "first half cast from graveyard via flashback",
        "red: 3, colorless: 2",
        &[
            (H, "02070488-9203-4304-9392-a111d20218c5", "grant", ""),
            (G, "0b1f2522-960c-405f-9622-4cadbc7ba545", "split", ""),
            (F, BEAR, "bear", ""),
            (F, FOREST, "l1", ""),
            (F, FOREST, "l2", ""),
        ],
        "A cast $grant targeting $split; \
         A cast $split choosing { mode_group 1 = [mode 1]; target_group 1 = [$bear]; };",
        &["$split.zone = exile", "$bear.zone = A.graveyard"],
    )]);
}

#[test]
fn a_sole_object_picked_unasked_is_accepted_when_named_afterward() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.picked\";\ncase = \"picked\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\n\
         state {{\n\
           mana A = {{ black: 1, colorless: 3 }};\n\
           card oracle \"0cf742c1-feb5-4108-9976-37fa58528212\" as $sac {{ owner = A; zone = hand; }}\n\
           card oracle \"{BEAR}\" as $b1 {{ owner = B; controller = B; zone = battlefield; }}\n\
           card oracle \"{CRAB}\" as $b2 {{ owner = B; controller = B; zone = battlefield; }}\n\
         }}\n\
         actions {{\n\
           A cast $sac;\n\
           B choose for $sac choice 0 = [$b1];\n\
           A choose for $sac choice 0 = [$sac];\n\
         }}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$sac.zone = A.graveyard;\n"), "{out}");
    assert!(out.contains("$b1.zone = B.graveyard;\n"), "{out}");
    assert!(out.contains("$b2.zone = battlefield;\n"), "{out}");
}

#[test]
fn a_permanent_entering_under_the_sole_opponent_accepts_their_name() {
    check(&[(
        "enters under B without asking",
        "colorless: 3",
        &[(H, "d958321b-789d-4f9a-bdbe-f907166a0216", "gift", "")],
        "A cast $gift; \
         A choose for $gift choice 0 = B;",
        &["$gift.zone = battlefield", "$gift.controller = B"],
    )]);
}

#[test]
fn library_cards_going_to_different_ends_are_not_reversed() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.together\";\ncase = \"together\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\n\
         state {{\n\
           mana A = {{ blue: 1, colorless: 1 }};\n\
           card oracle \"192f3c8a-1120-4f7f-ae0f-fe9bde59cd08\" as $look {{ owner = A; zone = hand; }}\n\
           zone A.library bottom_to_top {{\n\
             card oracle \"{FOREST}\" as $deep;\n\
             card oracle \"{BEAR}\" as $c3;\n\
             card oracle \"{CRAB}\" as $c2;\n\
             card oracle \"{ISLAND}\" as $c1;\n\
           }}\n\
         }}\n\
         actions {{\n\
           A cast $look;\n\
           A choose for $look choice 0 = $c1;\n\
           A choose for $look choice 0 = $c2;\n\
           A choose for $look choice 0 = $c3;\n\
         }}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$c1.zone = A.hand;\n"), "{out}");
    assert!(
        out.contains("A.library.objects = [$c3, $deep, $c2];\n"),
        "{out}"
    );
}

#[test]
fn naming_an_opponents_top_library_card_says_yes_to_milling_it() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.topcard\";\ncase = \"topcard\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\n\
         state {{\n\
           mana A = {{ blue: 1 }};\n\
           card oracle \"0fef3f4f-18b6-452c-a634-c870709abcf5\" as $peek {{ owner = A; zone = hand; }}\n\
           zone B.library bottom_to_top {{\n\
             card oracle \"{FOREST}\" as $deep;\n\
             card oracle \"{BEAR}\" as $top;\n\
           }}\n\
         }}\n\
         actions {{\n\
           A cast $peek targeting B;\n\
           A choose for $peek choice 0 = $top;\n\
         }}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$top.zone = B.graveyard;\n"), "{out}");
}

#[test]
fn combat_damage_assigned_to_defending_player_answers_as_though_unblocked() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.unblocked\";\ncase = \"unblocked\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\n\
         state {{\n\
           card oracle \"5b5e0df8-f8f0-40a1-9814-89d73a026ad0\" as $cat {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; }}\n\
           card oracle \"{BEAR}\" as $blocker {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}\n\
         }}\n\
         actions {{\n\
           A attack [$cat] at B hold;\n\
           B block [$blocker -> $cat];\n\
           A assign combat_damage from $cat = [B: 4];\n\
         }}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("B.life = 16;\n"), "{out}");
    assert!(out.contains("$blocker.zone = battlefield;\n"), "{out}");
}

#[test]
fn a_permanent_given_alternative_cost_is_chosen_when_offered_and_refused_when_absent() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    const GIVER: &str = "53716e0b-4d4e-40b0-8370-38e11f73d195";
    const ENCH: &str = "e3886fe8-9b76-4613-8891-4ec74657c087";
    const EXILE_ONLY: &str = "79b69b38-c01d-499a-a865-8c1cecf9fae0";
    check(&[
        (
            "both mana and given life cost are payable; mode 701600 picks the given cost",
            "white: 2, colorless: 1",
            &[(F, GIVER, "giver", ""), (H, ENCH, "ench", "")],
            "A cast $ench choosing { mode_group 1 = [mode 701600]; };",
            &[
                "A.life = 17",
                "$ench.zone = battlefield",
                "A.mana[0].amount = 2",
            ],
        ),
        (
            "only given life cost is payable; engine auto-takes it and mode 701600 passes",
            "",
            &[(F, GIVER, "giver", ""), (H, ENCH, "ench", "")],
            "A cast $ench choosing { mode_group 1 = [mode 701600]; };",
            &["A.life = 17", "$ench.zone = battlefield"],
        ),
        (
            "both mana and given life cost are payable; mode 701591 picks the mana cost",
            "white: 2, colorless: 1",
            &[(F, GIVER, "giver", ""), (H, ENCH, "ench", "")],
            "A cast $ench choosing { mode_group 1 = [mode 701591]; };",
            &["A.life = 20", "$ench.zone = battlefield"],
        ),
    ]);
    let (code, out) = play(
        "",
        "",
        &[(F, GIVER, "giver", ""), (H, ENCH, "ench", "")],
        "A cast $ench choosing { mode_group 1 = [mode 701591]; };",
    );
    assert_eq!(
        code,
        Code::Illegal,
        "mode 701591 when only the given cost is payable must be illegal: {out}"
    );
    let (code, out) = play(
        "",
        "green: 1, colorless: 1",
        &[(F, EXILE_ONLY, "giver", ""), (H, BEAR, "bear", "")],
        "A cast $bear choosing { mode_group 1 = [mode 701600]; };",
    );
    assert_eq!(
        code,
        Code::Illegal,
        "mode 701600 when a rule gives an alternative cost but the engine offers none is illegal: {out}"
    );
}

#[test]
fn named_top_card_ignores_created_ability_alias_on_yesno_flow() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    const ENTER_TRIGGER: &str = "1c29ae09-cc93-4a2a-b432-3c78ae01c1ed";
    const TARGET_CREATURE: &str = "2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e";
    check(&[(
        "created ability alias answers an optional yesno flow trigger",
        "black: 1, colorless: 4",
        &[(H, ENTER_TRIGGER, "cast", ""), (G, TARGET_CREATURE, "yard", "")],
        "A cast $cast hold; \
         A pass priority; B pass priority; \
         A choose for $cast choice 0 = $yard; \
         A pass priority; B pass priority; \
         A choose for $cast choice 0 = $created_ability_1;",
        &["$yard.zone = A.hand"],
    )]);
}

#[test]
fn casting_a_spell_restores_manual_autopay_state() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // A case that pays by hand (manual payment) keeps autopay disabled across
    // casts so a subsequent cast's mana window stays open for explicit payment.
    const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
    check(&[(
        "second cast still opens manual payment window after first cast",
        "green: 2, colorless: 2",
        &[
            (F, FOREST, "f1", ""),
            (F, FOREST, "f2", ""),
            (H, BEAR, "b1", ""),
            (H, BEAR, "b2", ""),
        ],
        "A cast $b1; A cast $b2; A payment activate $f1; A payment activate $f2; A payment commit;",
        &["$b1.zone = battlefield", "$b2.zone = battlefield"],
    )]);
}

/// CR 107.3c, 602.2b: a text-defined X is the number that text counts, and 0 only where the
/// cost asks a life or counter leg and it is 0, or the text itself counts 0.
#[test]
fn a_text_defined_x_takes_only_the_number_its_text_counts() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // Pay half your life: 10 at 20 life; 9 and 0 are not what it counts.
    let evil = &[(F, "81d6b42e-9c41-4d1e-bd28-4662e1fde572", "evil", "")][..];
    let (code, out) = play(
        "",
        "black: 3",
        evil,
        "A activate $evil ability printed 1 choosing { variable x = 10; };",
    );
    assert_eq!(code, Code::Legal, "{out}");
    for wrong in [9, 0] {
        let act = format!("A activate $evil ability printed 1 choosing {{ variable x = {wrong}; }};");
        let (code, out) = play("", "black: 3", evil, &act);
        assert_eq!(code, Code::Illegal, "x={wrong}: {out}");
    }
    // An imprinted card's mana value: 3 for the exiled card; 2 and 0 are not it.
    let portal = &[
        (H, "7f3b6c25-b855-4ea5-a8ad-d954a6cdffb7", "card", ""),
        (H, "7d592d5b-95cf-4416-9ade-1c23a8ba01d1", "good", ""),
    ][..];
    let act = |x: u32| {
        format!(
            "A cast $card; A choose for $card choice 0 = true; A choose for $card choice 0 = $good; \
             A activate $card ability printed 2 choosing {{ variable x = {x}; }};"
        )
    };
    let (code, out) = play("", "colorless: 8", portal, &act(3));
    assert_eq!(code, Code::Legal, "{out}");
    for wrong in [0, 2] {
        let (code, out) = play("", "colorless: 8", portal, &act(wrong));
        assert_eq!(code, Code::Illegal, "x={wrong}: {out}");
    }
}

/// CR 106.1b: the colours a case names are what the ability makes: one name for
/// mana all of that colour, several names for exactly those.
#[test]
fn the_colours_named_for_mana_are_the_ones_made() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let cases = [
        // {1}, {T}: Add {G}{W}.
        ("1436dd81-496e-42a5-b210-fb5b9cdf073f", "colorless: 1", 1, &["green white"][..], &["green", "white", "green colorless", "red"][..]),
        // {T}: Add {W} or {U}.
        ("ad1712d8-809f-410c-8b91-ffe6fb8a69a1", "", 2, &["blue"], &["blue blue", "blue red", "red"]),
        // {T}: Add {G}.
        ("5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d", "", 1, &["green"], &["green green", "green red", "red"]),
        // {T}: Add two mana in any combination of colors.
        ("d82618e7-494a-46d0-a19e-9cc647f96cfe", "", 1, &["red", "red blue"], &["red blue green"]),
    ];
    for (id, mana, line, right, wrong) in cases {
        for (names, want) in right
            .iter()
            .map(|n| (n, Code::Legal))
            .chain(wrong.iter().map(|n| (n, Code::Illegal)))
        {
            let act = format!("A activate $src ability printed {line} producing {names};");
            let (code, out) = play("", mana, &[(F, id, "src", "")], &act);
            assert_eq!(code, want, "{id} {names}: {out}");
        }
    }
}

/// CR 107.3a, 702.37e: the X of a creature turned face up is the number named for
/// it, and a case whose X cannot be paid names no game.
#[test]
fn the_x_of_a_face_up_morph_is_the_one_named() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let morph = &[(H, "40e5c7fe-4d7a-41c0-8b90-ea0b46a01c9d", "m", "")][..];
    let act = |x: u32| {
        format!(
            "A activate $m ability printed 1;\nA activate $m ability printed 1 choosing {{ variable x = {x}; }};"
        )
    };
    let (code, out) = play("", "red: 3, colorless: 3", morph, &act(0));
    assert_eq!(code, Code::Legal, "{out}");
    let (code, out) = play("", "red: 3, colorless: 3", morph, &act(2));
    assert_ne!(code, Code::Legal, "{out}");
    let (code, out) = play("", "red: 1, colorless: 7", morph, &act(2));
    assert_eq!(code, Code::Legal, "{out}");
}

/// CR 106.1b, 605.3b: a land whose one colour the text fixes needs none named,
/// however many counters are removed.
#[test]
fn a_fixed_colour_needs_no_name_with_an_x() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // {T}, Remove any number of storage counters: Add {B} for each one.
    let vault = &[(
        F,
        "e43413e4-be17-49af-978a-26210d05f52a",
        "vault",
        "controlled_since = before_current_turn; counters = {\"storage\": 3}; ",
    )][..];
    let act = "A activate $vault ability printed 4 choosing { variable x = 2; };";
    let (code, out) = play("", "", vault, act);
    assert_eq!(code, Code::Legal, "{out}");
}

/// CR 106.1b, 601.2h: floating mana the payment leaves unspent is no part of what
/// the ability made.
#[test]
fn mana_left_floating_is_not_what_the_ability_made() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // {1}, {T}: Add one mana of any color.
    let grotto = &[(F, "382d18a2-438e-4ae7-a83f-1658ef1f9b07", "land", "")][..];
    let act = "A activate $land ability printed 3 producing blue;\n\
               A payment spend colorless;\nA payment commit;";
    let (code, out) = play("", "colorless: 5", grotto, act);
    assert_eq!(code, Code::Legal, "{out}");
    // {1}, {T}: Add {G}{W}.
    let signet = &[(F, "1436dd81-496e-42a5-b210-fb5b9cdf073f", "land", "")][..];
    let act = "A activate $land ability printed 1 producing green;\n\
               A payment spend colorless;\nA payment commit;";
    let (code, out) = play("", "colorless: 5", signet, act);
    assert_eq!(code, Code::Illegal, "{out}");
}

/// CR 107.3c, 607.3: with two cards exiled X is the sum of their mana values,
/// so the mana value of one of them is not it.
#[test]
fn the_mana_value_of_one_of_two_exiled_cards_is_not_x() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let cards = &[
        (H, "47068c31-d07d-473c-aa89-6de8625f74df", "card", ""),
        (F, "cf751552-156f-4f81-ac94-9814dce099f9", "res", "controlled_since = before_current_turn; "),
        (H, "14c8f55d-d177-4c25-a931-ebeb9e6062a0", "bear", ""),
        (H, "342199e0-15b6-4824-83da-25caef2592b3", "giant", ""),
    ][..];
    let act = "A cast $card hold; A pass priority; B pass priority; \
               A activate $res ability printed 1 hold targeting $created_ability_1; \
               A pass priority; B pass priority; A pass priority; B pass priority; \
               A choose for $card choice 0 = true; A choose for $card choice 0 = $bear; \
               A pass priority; B pass priority; \
               A choose for $card choice 0 = true; A choose for $card choice 0 = $giant;";
    let turn = "turn { number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }\n";
    let (code, out) = play(turn, "colorless: 12", cards, act);
    assert_eq!(code, Code::Legal, "{out}");
    for x in [2, 4] {
        let more = format!("{act} A activate $card ability printed 2 choosing {{ variable x = {x}; }};");
        let (code, out) = play(turn, "colorless: 12", cards, &more);
        assert_eq!(code, Code::Illegal, "x={x}: {out}");
    }
    let sum = format!("{act} A activate $card ability printed 2 choosing {{ variable x = 6; }};");
    let (code, out) = play(turn, "colorless: 12", cards, &sum);
    assert_eq!(code, Code::Legal, "{out}");
}
