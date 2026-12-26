//! Which mana and which sources pay for a cast that the case leaves open, in `gx-scenario::vizier`
//! (CR 118.3a, 601.2g, 601.2h; docs/compliance.md#driving).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const RED_BURN: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
const GREEN_CREATURE: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const WHITE_CREATURE: &str = "39780477-01ba-40c6-8fe6-2178efb10b92";
const BLUE_CREATURE: &str = "218d9277-c179-4de3-9c7f-79b5a6d4fa38";
const ONE_GREEN: &str = "f88db161-3d00-4f45-b2a4-cbdc4f8e5312";
const CONVOKE_HYBRID: &str = "d709f396-021f-49eb-adb5-374aa790eaae";
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const SWAMP: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
/// Its coloured mana is for creature spells only.
const CREATURE_LAND: &str = "e3eb6f90-ccfc-41e7-bff6-0b378226bc7e";
/// Asks for {1} when a nontoken creature of its controller dies.
const PAY_ON_DEATH: &str = "693d20e9-ad92-44ad-9190-d247c94660eb";

fn hand(id: &str, alias: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = hand; }}\n")
}

fn bf(id: &str, alias: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = before_current_turn; }}\n"
    )
}

fn holds(state: &str, actions: &str, expected: &[&str]) {
    let src = format!(
        "compliance = 5;\nid = \"gx.payer\";\ncase = \"payer\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    for fact in expected {
        assert!(out.contains(&format!("{fact};\n")), "{fact} missing:\n{out}");
    }
}

fn no_cards() -> bool {
    gx_front::ogram::default_dir().is_none()
}

#[test]
fn the_mana_of_the_sources_named_is_spent_when_the_last_one_closes_the_window() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 2, colorless: 1 }};\n{}{}{}{}",
        hand(GREEN_CREATURE, "c"),
        hand(RED_BURN, "burn"),
        bf(FOREST, "forest"),
        bf(SWAMP, "swamp")
    );
    holds(
        &state,
        "A cast $c;\nA payment activate $forest;\nA payment activate $swamp;\nA payment commit;",
        &[
            "$c.zone = battlefield",
            "A.mana[0].kind = red",
            "A.mana[0].amount = 2",
            "A.mana[1].kind = colorless",
            "A.mana[1].amount = 1",
        ],
    );
}

#[test]
fn a_cast_paid_with_helpers_is_done_before_the_next_cast() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 3, red: 1 }};\n{}{}{}{}",
        hand(CONVOKE_HYBRID, "c"),
        hand(RED_BURN, "burn"),
        bf(WHITE_CREATURE, "white"),
        bf(BLUE_CREATURE, "blue")
    );
    holds(
        &state,
        "A cast $c;\nA cast $burn targeting B;",
        &["$c.zone = battlefield", "B.life = 18"],
    );
}

#[test]
fn a_cast_taps_no_more_restricted_lands_than_it_needs() {
    if no_cards() {
        return;
    }
    let lands: String = ["l1", "l2", "l3"].map(|a| bf(CREATURE_LAND, a)).concat();
    let state = format!(
        "{}{}{lands}",
        hand(ONE_GREEN, "first"),
        hand(GREEN_CREATURE, "second")
    );
    holds(
        &state,
        "A cast $first;\nA cast $second;",
        &["$first.zone = battlefield", "$second.zone = battlefield"],
    );
}

#[test]
fn a_payment_named_after_a_paid_cast_answers_the_next_question() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n{}{}{}{}",
        hand(RED_BURN, "burn"),
        bf(PAY_ON_DEATH, "asker"),
        bf(GREEN_CREATURE, "bear"),
        bf(FOREST, "forest")
    );
    holds(
        &state,
        "A cast $burn targeting $bear;\nA payment auto;",
        &["$asker.zone = A.hand", "$forest.tapped = true"],
    );
}

/// Asks for 2 life as it enters, or enters tapped.
const LIFE_LAND: &str = "16052b52-ade1-406f-a06b-ce7ea607fb63";
/// Asks to show a Mountain or Forest card as it enters, or enters tapped.
const SHOW_LAND: &str = "00de57d2-7cb6-4337-9bc6-f6711e4dfabf";
/// Its controller may pay {X} when a creature they control dies, and gains X life.
const PAY_X_ON_DEATH: &str = "87a4caa4-cb08-4a0c-b57a-d6d8474b1f5e";
/// Gives {E}{E}{E}, then any amount of {E} may be paid for that much damage.
const ENERGY_BURN: &str = "d8dd7e7f-0053-44bb-bac0-1a08843d4c49";
const BIG_CREATURE: &str = "075fd933-689c-4199-85bd-e7994d936145";

#[test]
fn the_first_answer_to_an_entry_price_is_the_refusal_and_the_second_pays() {
    if no_cards() {
        return;
    }
    for (n, tapped, life) in [(1, true, 20), (2, false, 18)] {
        holds(
            &hand(LIFE_LAND, "land"),
            &format!("A play $land;\nA choose for $land choice 0 = {n};"),
            &[
                &format!("$land.tapped = {tapped}"),
                &format!("A.life = {life}"),
            ],
        );
        holds(
            &(hand(SHOW_LAND, "land") + &hand(FOREST, "forest")),
            &format!("A play $land;\nA choose for $land choice 0 = {n};"),
            &[&format!("$land.tapped = {tapped}")],
        );
    }
}

#[test]
fn an_amount_to_pay_is_counted_from_one_for_paying_nothing() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1, colorless: 1 }};\n{}{}",
        hand(ENERGY_BURN, "burn"),
        bf(BIG_CREATURE, "crab")
    );
    for (n, left, damage) in [(2, 2, 1), (3, 1, 2)] {
        holds(
            &state,
            &format!("A cast $burn targeting $crab;\nA choose for $burn choice 0 = {n};"),
            &[
                &format!("A.counter[\"energy\"] = {left}"),
                &format!("$crab.damage = {damage}"),
            ],
        );
    }
}

#[test]
fn the_x_of_an_offered_cost_is_the_number_named() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1, colorless: 3 }};\n{}{}{}",
        hand(RED_BURN, "burn"),
        bf(PAY_X_ON_DEATH, "vigil"),
        bf(GREEN_CREATURE, "bear")
    );
    holds(
        &state,
        "A cast $burn targeting $bear;\nA variables x = 2;",
        &["A.life = 22", "A.mana[0].amount = 1"],
    );
}

/// Adds two mana for a hybrid one: both of one colour, one of each, or both of the other.
const FILTER_LAND: &str = "e9f5feb2-2c1a-46ce-885a-4f378d7d10af";
/// Its second ability divides 2 damage among one or two targets.
const DIVIDER: &str = "fffdc2ac-bde4-4e4c-a5bd-0e6c6e49ad91";

#[test]
fn an_offered_cost_left_unanswered_is_paid_and_a_no_declines_it() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n{}{}{}{}",
        hand(RED_BURN, "burn"),
        bf(PAY_ON_DEATH, "asker"),
        bf(GREEN_CREATURE, "bear"),
        bf(FOREST, "forest")
    );
    let paid = ["$asker.zone = A.hand", "$forest.tapped = true"];
    holds(&state, "A cast $burn targeting $bear;", &paid);
    let kept = ["$asker.zone = battlefield", "$forest.tapped = false"];
    let cast = "A cast $burn targeting $bear;\n";
    holds(&state, &format!("{cast}A payment cancel;"), &kept);
    holds(&state, &format!("{cast}A choose for $asker choice 0 = false;"), &kept);
}

#[test]
fn a_mode_named_with_a_mana_ability_is_what_it_adds() {
    if no_cards() {
        return;
    }
    let state = format!("mana A = {{ white: 1 }};\n{}", bf(FILTER_LAND, "land"));
    for (mode, first, second) in [(1, ("white", 2), None), (2, ("white", 1), Some(("blue", 1)))] {
        let mut want = vec![
            format!("A.mana[0].kind = {}", first.0),
            format!("A.mana[0].amount = {}", first.1),
        ];
        if let Some((kind, n)) = second {
            want.push(format!("A.mana[1].kind = {kind}"));
            want.push(format!("A.mana[1].amount = {n}"));
        }
        holds(
            &state,
            &format!(
                "A activate $land ability printed 2 choosing {{ mode_group 1 = [mode {mode}]; }};"
            ),
            &want.iter().map(String::as_str).collect::<Vec<_>>(),
        );
    }
}

#[test]
fn mana_made_last_in_a_combat_step_is_still_there() {
    if no_cards() {
        return;
    }
    let state = format!("{}{}", bf(GREEN_CREATURE, "bear"), bf(FOREST, "forest"));
    holds(
        &state,
        "A attack [$bear] at B hold;\nA activate $forest ability printed 1;",
        &["A.mana[0].kind = green", "A.mana[0].amount = 1"],
    );
}

#[test]
fn the_shares_named_with_an_activation_are_dealt() {
    if no_cards() {
        return;
    }
    let state = format!(
        "card oracle \"{DIVIDER}\" as $walker {{ owner = A; controller = A; zone = battlefield; \
         counters = {{\"loyalty\": 4}}; }}\n{}",
        bf(BIG_CREATURE, "crab")
    );
    holds(
        &state,
        "A activate $walker ability printed 2 choosing { target_group 1 = [$crab, B]; \
         divisions 1 = [1, 1]; };",
        &["$crab.damage = 1", "B.life = 19"],
    );
}

/// Its controller makes two piles of the creature cards in their graveyard; an opponent picks the
/// one that is exiled and the other comes back.
const TWO_PILES: &str = "b2ae0968-28ed-4ebb-a4e8-69ff6e6a6f1d";

#[test]
fn the_first_of_two_piles_is_the_one_that_was_named() {
    if no_cards() {
        return;
    }
    let dead = |id: &str, alias: &str| {
        format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = graveyard; }}\n")
    };
    let state = format!(
        "mana A = {{ white: 5 }};\n{}{}{}",
        hand(TWO_PILES, "piles"),
        dead(GREEN_CREATURE, "bear"),
        dead(BIG_CREATURE, "crab")
    );
    for (n, bear, crab) in [(1, "exile", "battlefield"), (2, "battlefield", "exile")] {
        let zones = [
            format!("$bear.zone = {bear}"),
            format!("$crab.zone = {crab}"),
        ];
        holds(
            &state,
            &format!(
                "A cast $piles;\nA choose for $piles choice 0 = [$bear];\n\
                 A choose for $piles choice 0 = B;\nB choose for $piles choice 0 = {n};"
            ),
            &zones.each_ref().map(String::as_str),
        );
    }
}

/// A creature that dies under an opponent is exiled instead, and its controller may make a token.
const EXILE_AND_TOKEN: &str = "0523e271-5e0b-4e4b-9eac-86f915d18952";
/// Every card that would go to a graveyard is exiled instead.
const EXILE_ALL: &str = "087f9ad7-e74f-40e2-8102-1ed2925d0418";

#[test]
fn true_for_the_source_of_a_replacement_effect_applies_that_one() {
    if no_cards() {
        return;
    }
    // CR 616.1: the creature's controller chooses which of the two applies.
    let state = format!(
        "mana A = {{ red: 1 }};\n{}{}{}card oracle \"{GREEN_CREATURE}\" as $bear {{ owner = B; \
         controller = B; zone = battlefield; }}\n",
        hand(RED_BURN, "burn"),
        bf(EXILE_AND_TOKEN, "maker"),
        bf(EXILE_ALL, "all")
    );
    let choose = |of: &str| {
        format!("A cast $burn targeting $bear;\nB choose for ${of} choice 0 = true;")
    };
    holds(&state, &choose("all"), &["$bear.zone = exile", "stack.objects = []"]);
    holds(
        &state,
        &choose("maker"),
        &["$bear.zone = exile", "stack.objects = [$stack_ability_1]"],
    );
}

/// As it becomes blocked it may deal its power to a creature instead of combat damage.
const BLOCKED_STRIKE: &str = "f973daa7-241e-4eb7-9d98-9ea7557caa3a";

#[test]
fn abilities_of_blocked_creatures_are_numbered_as_the_blocks_are_declared() {
    if no_cards() {
        return;
    }
    let theirs = |alias: &str| {
        format!(
            "card oracle \"{BIG_CREATURE}\" as ${alias} {{ owner = B; controller = B; \
             zone = battlefield; }}\n"
        )
    };
    let state = format!(
        "{}card oracle \"{BLOCKED_STRIKE}\" as $abe {{ owner = A; controller = A; \
         zone = battlefield; controlled_since = before_current_turn; counters = {{\"+1/+1\": 1}}; \
         }}\n{}{}{}",
        bf(BLOCKED_STRIKE, "zed"),
        theirs("one"),
        theirs("two"),
        theirs("idle")
    );
    // The second in the order resolves first (CR 603.3b, 405.5): $abe's, with one power more.
    holds(
        &state,
        "A attack [$zed, $abe] at B hold;\nB block [$one -> $zed, $two -> $abe];\n\
         A choose for $zed choice 0 = ordered [1, 2];\nA choose for $zed choice 0 = $idle;\n\
         A choose for $abe choice 0 = $idle;\nA pass priority;\nB pass priority;\n\
         A choose for $abe choice 0 = true;\nA pass priority;\nB pass priority;\n\
         A choose for $zed choice 0 = false;\nA pass priority;\nB pass priority;",
        &["$idle.damage = 3", "$one.damage = 2", "$two.damage = 0"],
    );
}

/// Each player may search for up to X creature cards.
const SEARCH_FOR_CREATURES: &str = "76587fa5-29eb-480f-a865-480cd39b1da7";

#[test]
fn a_list_of_numbers_counts_the_objects_as_one_number_does() {
    if no_cards() {
        return;
    }
    for library in [["one", "two"], ["two", "one"]] {
        let state = format!(
            "mana A = {{ green: 2, colorless: 2 }};\n{}zone A.library bottom_to_top {{ {} }}\n",
            hand(SEARCH_FOR_CREATURES, "harvest"),
            library.map(|a| format!("card oracle \"{GREEN_CREATURE}\" as ${a};")).concat()
        );
        holds(
            &state,
            "A cast $harvest choosing { variable x = 1; };\n\
             A choose for $harvest choice 0 = true;\n\
             A choose for $harvest choice 0 = [1];\n\
             B choose for $harvest choice 0 = false;",
            &["$one.zone = A.hand", "$two.zone = A.library"],
        );
    }
}

/// {2}{G}, asked when a land enters under its owner's control, returns it from their graveyard.
const BACK_ON_LAND: &str = "cc965557-f69e-4689-8791-d3618e4ffbfa";

#[test]
fn a_card_that_changed_zones_is_numbered_after_those_that_stayed() {
    if no_cards() {
        return;
    }
    let land = format!("card oracle \"{FOREST}\" as $land {{ owner = A; zone = hand; }}\n");
    let state = format!(
        "mana A = {{ red: 1, green: 1, colorless: 2 }};\n{}{}{land}\
         card oracle \"{BACK_ON_LAND}\" as $older {{ owner = A; zone = graveyard; }}\n",
        bf(BACK_ON_LAND, "newer"),
        hand(RED_BURN, "burn"),
    );
    // The second named is put on the stack last and resolves first.
    holds(
        &state,
        "A cast $burn targeting $newer;\nA play $land;\n\
         A choose for $newer choice 0 = ordered [1, 2];\n\
         A pass priority;\nB pass priority;\nA payment auto;\n\
         A pass priority;\nB pass priority;\nA payment cancel;",
        &["$newer.zone = A.hand", "$older.zone = A.graveyard"],
    );
}

/// When it dies its controller may exile it to search for an enchantment card.
const EXILE_TO_SEARCH: &str = "e3c85068-b4b6-40b9-a16c-5c3b2d059ec4";

#[test]
fn a_yes_to_a_cost_with_one_object_pays_it() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n{}{}zone A.library bottom_to_top {{ \
         card oracle \"{GREEN_CREATURE}\" as $bear; }}\n",
        hand(RED_BURN, "burn"),
        bf(EXILE_TO_SEARCH, "rector")
    );
    holds(
        &state,
        "A cast $burn targeting $rector;\nA choose for $rector choice 0 = true;",
        &["$rector.zone = exile", "stack.objects = []"],
    );
}

#[test]
fn an_empty_list_at_a_cost_of_mana_alone_pays_it() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n{}{}{}{}",
        hand(RED_BURN, "burn"),
        bf(PAY_ON_DEATH, "asker"),
        bf(GREEN_CREATURE, "bear"),
        bf(FOREST, "forest")
    );
    holds(
        &state,
        "A cast $burn targeting $bear;\nA choose for $asker choice 0 = [];",
        &["$asker.zone = A.hand", "$forest.tapped = true"],
    );
}

#[test]
fn a_number_at_an_offered_mana_cost_with_x_is_the_x() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1, colorless: 3 }};\n{}{}{}",
        hand(RED_BURN, "burn"),
        bf(PAY_X_ON_DEATH, "vigil"),
        bf(GREEN_CREATURE, "bear")
    );
    holds(
        &state,
        "A cast $burn targeting $bear;\nA choose for $vigil choice 0 = 2;",
        &["A.life = 22", "A.mana[0].amount = 1"],
    );
}

/// Exiles any number of the top three cards of a library, the rest go back on top in any order.
const LOOK_AND_EXILE: &str = "cab67380-4e1a-4210-a98b-d2a21022b4b7";

#[test]
fn the_cards_put_back_after_a_look_that_exiles_are_named_from_the_top() {
    if no_cards() {
        return;
    }
    let cards = ["deep", "low", "mid", "high"]
        .map(|a| format!("card oracle \"{FOREST}\" as ${a};"))
        .concat();
    let state = format!(
        "mana A = {{ black: 1, blue: 1, colorless: 2 }};\n{}zone B.library bottom_to_top {{ {cards} }}\n",
        hand(LOOK_AND_EXILE, "look")
    );
    holds(
        &state,
        "A cast $look targeting B;\nA choose for $look choice 0 = [$mid];\n\
         A choose for $look choice 0 = ordered [$low, $high];",
        &["$mid.zone = exile", "B.library.objects = [$deep, $high, $low]"],
    );
}
