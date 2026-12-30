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
    check(&[(
        "the card of two colours is for the word that is left",
        "black: 1, colorless: 2",
        &[
            (H, "7ea1b0e8-a577-47e2-b4cb-a6ca973742d0", "spell", ""),
            (G, BEAR, "green", ""),
            (G, "32c10a3e-85b0-49af-9b23-81d0b7e407df", "other", ""),
        ],
        "A cast $spell choosing { target_group 1 = [$green]; };",
        &["$green.zone = A.hand", "$other.zone = A.graveyard"],
    )]);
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
