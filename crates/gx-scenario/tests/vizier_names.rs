//! What a case names beside its own cards: a copy on the stack, the ability
//! that asks, a token's name used again, a colour given ahead, an object that
//! pays a cost, and the number of a granted line (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

fn run(state: &str, acts: &str) -> Option<(Code, String)> {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_names: no .cards/oracle-grammar; skipped");
        return None;
    }
    let src = format!(
        "compliance = 5; id = \"gx.names\"; case = \"names\"; rules = \"r\"; oracle = \"o\"; \
         defaults = isolated_action_v3; state {{ {state} }} actions {{ {acts} checkpoint; assert_replay; }}"
    );
    let (code, out) = answer(src.as_bytes());
    Some((code, String::from_utf8(out).expect("UTF-8")))
}

fn legal(state: &str, acts: &str, facts: &[&str]) {
    let Some((code, out)) = run(state, acts) else {
        return;
    };
    assert_eq!(code, Code::Legal, "{acts}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn illegal(state: &str, acts: &str) {
    if let Some((code, out)) = run(state, acts) {
        assert_eq!(code, Code::Illegal, "{acts}\n{out}");
    }
}

/// CR 707.10: `$created_copy_1` is the first copy of a spell on the stack.
#[test]
fn a_spell_targets_a_created_copy() {
    legal(
        "mana B = { blue: 2 }; card oracle \"c6932bcf-d66b-42c1-8ca4-6a4573e0f6bf\" as $subject { \
         owner = A; controller = A; zone = hand; } card oracle \
         \"29233aa4-3fa0-4074-ad0f-c8e7101052f3\" as $fodder { owner = A; controller = A; zone = \
         battlefield; } card oracle \"59edd0e7-37c2-45f9-9f9d-8002be459662\" as $target { owner = \
         B; controller = B; zone = battlefield; } card oracle \
         \"cc2b6e58-2d6f-495e-95f3-9496105c4cba\" as $walker { counters = { \"loyalty\": 6 }; \
         owner = B; controller = B; zone = battlefield; } mana A = { colorless: 1, red: 1 };",
        "A cast $subject hold choosing { target_group 1 = [$target]; mode_group 1 = [mode 2]; \
         sacrifice = $fodder; } A pass priority; B pass priority; A choose for $subject choice 0 \
         = $walker; A pass priority; B cast oracle \"cc187110-1148-4090-bbb8-e205694a39f5\" as \
         $counter targeting $created_copy_1; A pass priority; B pass priority; A pass priority; B \
         pass priority;",
        &[
            "$target.damage = 2",
            "$walker.counter[\"loyalty\"] = 6",
            "$counter.zone = B.graveyard",
        ],
    );
}

/// CR 608.2d: naming the ability that asks takes its "you may".
#[test]
fn naming_the_ability_that_asks_says_yes() {
    legal(
        "turn { number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; } \
         priority { holder = A; started_with = A; passed = []; } mana A = { black: 2, colorless: \
         8 }; card oracle \"1c29ae09-cc93-4a2a-b432-3c78ae01c1ed\" as $scavengers { owner = A; \
         controller = A; zone = hand; } card oracle \"1c29ae09-cc93-4a2a-b432-3c78ae01c1ed\" as \
         $scavengers_decline { owner = A; controller = A; zone = hand; } card oracle \
         \"852edc00-9d98-427c-9869-7d0c8c121118\" as $graf_rats { owner = A; controller = A; zone \
         = battlefield; controlled_since = before_current_turn; } card oracle \
         \"2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e\" as $eligible { owner = A; zone = graveyard; } \
         card oracle \"2f5bf099-2e01-4e1c-9ebf-0ce0ac66939e\" as $declined_target { owner = A; \
         zone = graveyard; } card oracle \"342199e0-15b6-4824-83da-25caef2592b3\" as \
         $too_expensive { owner = A; zone = graveyard; } card oracle \
         \"32c10a3e-85b0-49af-9b23-81d0b7e407df\" as $foreign { owner = B; zone = graveyard; }",
        "A cast $scavengers hold; A pass priority; B pass priority; A choose for $scavengers \
         choice 0 = $eligible; A pass priority; B pass priority; A choose for $scavengers choice \
         0 = $created_ability_1; A cast $scavengers_decline hold; A pass priority; B pass \
         priority; A choose for $scavengers_decline choice 0 = $declined_target; A pass priority; \
         B pass priority; A choose for $scavengers_decline choice 0 = []; A pass priority; B pass \
         priority; A pass priority; B pass priority; A choose for $graf_rats choice 0 = \
         $scavengers; A pass priority; B pass priority;",
        &[
            "$eligible.zone = A.hand",
            "$declined_target.zone = A.graveyard",
            "$scavengers.power = 5",
        ],
    );
}

/// CR 111.7: once a token is gone its generated name passes to the next one.
#[test]
fn a_token_name_is_used_again() {
    legal(
        "mana A = { blue: 1, colorless: 4 }; card oracle \"17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24\" \
         as $drawn { owner = A; zone = library; }",
        "A cast oracle \"9dc6281b-08e0-4c66-9aef-abc7184ca36a\" as $pirates; A activate \
         $created_token_1 ability printed 1 producing blue; A cast oracle \
         \"c81ca8ff-92f3-481e-82f7-0673b6c74ea0\" as $first_spell; A activate $created_token_1 \
         ability printed 1 producing red; A cast oracle \"7aa31280-12c3-479d-a6dd-f1c669043083\" \
         as $second_spell targeting B;",
        &[
            "$drawn.zone = A.hand",
            "B.life = 18",
            "battlefield.objects = [$pirates]",
        ],
    );
}

/// CR 608.2d, 105.3: a colour named in the activation is the one the case then
/// answers with.
#[test]
fn a_colour_named_ahead_is_the_one_chosen() {
    legal(
        "card oracle \"61473d8e-45f1-4753-918d-04918a466031\" as $tomb { owner = A; controller = \
         A; zone = battlefield; controlled_since = before_current_turn; } card oracle \
         \"aff20717-265d-4214-a8f5-f520bb243cb5\" as $target { owner = A; controller = A; zone = \
         battlefield; controlled_since = before_current_turn; } mana A = { colorless: 2 };",
        "A activate $tomb ability printed 1 choosing { target_group 1 = [$target]; choice 1 = \
         color blue; } A choose for $tomb choice 0 = 2;",
        &[
            "$target.colors = [blue]",
        ],
    );
}

/// CR 118.8, 601.2h: a permanent returned to pay a cost.
#[test]
fn a_permanent_returned_pays_the_cost() {
    legal(
        "mana A = { colorless: 1, blue: 1 }; card oracle \"0ee28549-5909-4372-8376-34010b7b6654\" \
         as $subject { owner = A; controller = A; zone = hand; } card oracle \
         \"b2c6aa39-2d2a-459c-a555-fb48ba993373\" as $borrowed { owner = B; controller = A; zone \
         = battlefield; tapped = true; } card oracle \"b2c6aa39-2d2a-459c-a555-fb48ba993373\" as \
         $control { owner = B; controller = B; zone = battlefield; }",
        "A cast $subject hold choosing { return = [$borrowed]; } A pass priority; B pass \
         priority;",
        &[
            "$subject.zone = battlefield",
            "$borrowed.zone = B.hand",
        ],
    );
}

/// CR 601.2h: an object that can pay no cost of the spell makes the cast illegal.
#[test]
fn an_object_that_pays_no_cost_is_illegal() {
    illegal(
        "card oracle \"c4023e1f-26e3-4225-98d0-3d33f6654616\" as $subject { owner = A; zone = \
         hand; } card oracle \"84122d1e-7657-42fa-8724-c4a3a19729a6\" as $target { owner = B; \
         controller = B; zone = battlefield; } card oracle \
         \"7422f43d-0c1e-42cb-864d-1c63f2ec533a\" as $witness { owner = A; zone = graveyard; } \
         mana A = { black: 2 };",
        "A cast $subject choosing { target_group 1 = [$target]; sacrifice = $witness; }",
    );
}

/// CR 702.146a: a card without disturb is not cast from the graveyard as its back.
#[test]
fn a_back_face_without_disturb_is_illegal() {
    illegal(
        "card oracle \"c7b1aaff-e2c3-427c-8478-1fd053f7ffb2\" as $subject { owner = A; zone = \
         A.graveyard; } mana A = { colorless: 3, red: 1 };",
        "A cast $subject face back;",
    );
}

/// CR 113.10a, 702.21a: a granted ward is the first granted line, the mana
/// ability after it the second.
#[test]
fn a_granted_ward_counts_as_a_line() {
    legal(
        "mana A = { green: 3, colorless: 7 }; mana B = { red: 1, colorless: 2 }; card oracle \
         \"523cca7d-7d21-45de-b82d-58e777bf7f72\" as $target { owner = A; controller = A; zone = \
         battlefield; controlled_since = before_current_turn; } card oracle \
         \"22076484-e9d5-4f33-8cf3-b9b427436b05\" as $gear { owner = A; controller = A; zone = \
         battlefield; } card oracle \"83959c3d-053c-4d95-a1b0-fe92f2b906db\" as $aura { owner = A; \
         controller = A; zone = hand; }",
        "A activate $gear ability printed 3 targeting $target; A cast $aura targeting $target; \
         A activate $target ability printed 2; A cast oracle \"9a02a9a7-39d9-4763-85d3-747a0540b60b\" as \
         $payoff; A pass priority; B cast oracle \"4457ed35-7c10-48c8-9776-456485fdf070\" as \
         $bolt targeting $target; B payment auto; A pass priority; B pass priority;",
        &[
            "$aura.zone = battlefield",
            "$target.tapped = true",
            "$target.damage = 3",
            "$payoff.zone = battlefield",
        ],
    );
}

/// CR 113.1: "blocks or becomes blocked" is one line, however it compiled.
#[test]
fn becomes_blocked_or_blocks_is_one_line() {
    legal(
        "card oracle \"8a7c6391-020a-4d7a-8abb-702631bbee56\" as $animator { owner = A; \
         controller = A; zone = battlefield; } turn { number = 2; active = A; phase = \
         precombat_main; step = none; upcoming = [B, A]; } priority { holder = A; started_with = \
         A; passed = []; } mana A = { colorless: 8, red: 4 }; card oracle \
         \"3e150025-51c2-4b92-970c-a89e83210e68\" as $gear { owner = A; controller = A; zone = \
         battlefield; } card oracle \"32c10a3e-85b0-49af-9b23-81d0b7e407df\" as $first { owner = \
         A; controller = A; zone = battlefield; } card oracle \
         \"32c10a3e-85b0-49af-9b23-81d0b7e407df\" as $second { owner = A; controller = A; zone = \
         battlefield; } card oracle \"32c10a3e-85b0-49af-9b23-81d0b7e407df\" as $opponent { owner \
         = B; controller = B; zone = battlefield; } card oracle \
         \"17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24\" as $noncreature { owner = A; controller = A; \
         zone = battlefield; }",
        "A activate $animator ability printed 2 targeting $gear; A activate $gear ability printed \
         2 targeting $first;",
        &[
            "$gear.card_types = [\"Artifact\", \"Creature\"]",
            "$first.power = 2",
        ],
    );
}

/// CR 113.10a: a line past what is granted is illegal, with the grant's source
/// attached.
#[test]
fn a_line_past_the_grants_is_illegal() {
    illegal(
        "turn { number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; } \
         player A { life = 20; } player B { life = 20; } mana A = { red: 6 }; card oracle \
         \"e7819a6d-a518-4400-8e30-2a528878fd8a\" as $wizard_skill_one { owner = A; controller = \
         A; zone = hand; } card oracle \"e7819a6d-a518-4400-8e30-2a528878fd8a\" as \
         $wizard_skill_two { owner = A; controller = A; zone = hand; } card oracle \
         \"e7819a6d-a518-4400-8e30-2a528878fd8a\" as $soldier_skill { owner = A; controller = A; \
         zone = hand; } card oracle \"8a268636-75d5-4631-8272-8b001f569db5\" as $wizard_one { \
         owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; } \
         card oracle \"8a268636-75d5-4631-8272-8b001f569db5\" as $wizard_two { owner = A; \
         controller = A; zone = battlefield; controlled_since = before_current_turn; } card \
         oracle \"17969b71-9612-45ff-b789-1c033f832154\" as $soldier { owner = A; controller = A; \
         zone = battlefield; controlled_since = before_current_turn; } card oracle \
         \"08e6c786-d553-4c23-9137-cfad84146739\" as $one_damage_target { counters = { \"+1/+1\": \
         1 }; owner = B; controller = B; zone = battlefield; } card oracle \
         \"08e6c786-d553-4c23-9137-cfad84146739\" as $two_damage_target { counters = { \"+1/+1\": \
         1 }; owner = B; controller = B; zone = battlefield; } card oracle \
         \"08e6c786-d553-4c23-9137-cfad84146739\" as $nonwizard_target { counters = { \"+1/+1\": \
         1 }; owner = B; controller = B; zone = battlefield; }",
        "A cast $wizard_skill_one targeting $wizard_one; A cast $wizard_skill_two targeting \
         $wizard_two; A cast $soldier_skill targeting $soldier; A activate $wizard_one ability \
         printed 1 targeting $one_damage_target; A activate $wizard_two ability printed 2 \
         targeting $two_damage_target; A activate $soldier ability printed 2 targeting \
         $nonwizard_target;",
    );
}

/// CR 114.1: an emblem is named in the order it was made and has a controller.
#[test]
fn an_emblem_has_a_name_and_a_controller() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_names: no .cards/oracle-grammar; skipped");
        return;
    }
    let src = "compliance = 5;\nid = \"gx.emblem\";\ncase = \"emblem\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {\ncard oracle \"131096a3-2d53-4ec2-96d3-fcb58e698a13\" as $walker \
         { owner = A; controller = A; zone = battlefield; counters = { \"loyalty\": 9 }; }\n}\n\
         actions {\nA activate $walker ability printed 3;\n}\n";
    let (code, out) = gx_scenario::vizier::answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, gx_oracle::vizier::Code::Legal, "{out}");
    for f in [
        "command.objects = [$created_emblem_1]",
        "$created_emblem_1.controller = A",
        "$created_emblem_1.role = emblem",
    ] {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

/// Both players of two pass.
const RESOLVE: &str = "A pass priority;\nB pass priority;\n";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn card(alias: &str, id: &str, seat: &str, zone: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = {seat}; controller = {seat}; zone = {zone}; }}\n")
}

fn library(cards: &[(&str, &str)]) -> String {
    let cards: Vec<String> = (cards.iter())
        .map(|(alias, id)| format!("card oracle \"{id}\" as ${alias};"))
        .collect();
    format!("zone A.library bottom_to_top {{ {} }}\n", cards.join(" "))
}

/// CR 702.140c, 731.2c: 1 puts a mutating creature spell on top and 2 under, and the merged permanent keeps the name
/// of the one that was there. CR 731.3: apart, that name goes with the top card, and the other has a name made for it.
#[test]
fn a_merged_permanent_keeps_its_name() {
    let state = "mana A = { blue: 3, colorless: 1 };\n".to_string()
        + &card("m", "0b718d21-6873-4613-ad15-660d30527fcd", "A", "hand")
        + &card("host", "448da389-81db-4931-9cf7-3fde0ce9392f", "A", "battlefield")
        + &card("b", "837182db-1bf3-4a2c-bd01-1af9d9873561", "A", "hand");
    for (n, top, other) in [(1, 2, 3), (2, 3, 2)] {
        let cast = format!(
            "A cast $m choosing {{ mode_group 1 = [mode 2]; target_group 1 = [$host]; }};\n\
             A choose for $m choice 0 = {n};\n"
        );
        let (top, other) = (
            format!("$host.toughness = {top}"),
            format!("$materialized_component_1.toughness = {other}"),
        );
        legal(&state, &cast, &["battlefield.objects = [$host]", &top]);
        let hand = "A.hand.objects = [$host, $materialized_component_1]";
        legal(&state, &(cast + "A cast $b targeting $host;"), &[hand, &top, &other]);
    }
}

/// CR 709.3a, 716.3: a face of a card that a rule has its player cast is that rule's number with the face's place
/// behind it.
#[test]
fn a_face_is_named_by_its_place() {
    let state = "mana A = { red: 1, colorless: 4 };\n".to_string()
        + &card("p", "a0e85762-e433-4a23-bbee-69daeebb5898", "A", "battlefield")
        + &card("t", "d6ffdaf0-ac08-4de9-bbce-2eab2f86bcca", "B", "battlefield")
        + &library(&[("u", "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6"), ("g", "d6d72f5f-8f5d-4180-b514-f22ff5482902")]);
    let find = "A activate $p ability printed 2;\nA choose for $p choice 0 = $g;\nA choose for $g choice 0 = ";
    let creature = format!("{find}264001;\n{RESOLVE}");
    legal(&state, &creature, &["$g.zone = battlefield", "$t.zone = battlefield"]);
    let adventure = format!("{find}264002;\nA choose for $g choice 0 = $t;\n{RESOLVE}");
    legal(&state, &adventure, &["$g.zone = exile", "$t.zone = B.graveyard"]);
    illegal(&state, &format!("{find}264003;"));
}

/// CR 701.38d: the number of a vote also says yes to one more vote. CR 700.3: 1 is the pile chosen, 2 the other.
#[test]
fn a_number_answers_one_more_vote_and_a_choice_of_piles() {
    let voter = "mana A = { white: 1, blue: 1, black: 1, colorless: 3 };\n".to_string()
        + &card("t", "f4e0b557-4f80-4b7c-bfcc-6d4c468faf2e", "A", "hand");
    let votes = "A cast $t;\nA choose for $t choice 0 = 1;\nA choose for $t choice 0 = 2;\nB choose for $t choice 0 = 2;";
    let three = "battlefield.objects = [$created_token_1, $created_token_2, $created_token_3, $t]";
    legal(&voter, votes, &[three]);
    let forest = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
    let piles = "mana A = { blue: 2, colorless: 4 };\n".to_string()
        + &card("u", "7492ea06-24d5-4a1f-a6ac-c33743e91aa7", "A", "hand")
        + &library(&[("c5", forest), ("c4", forest), ("c3", forest), ("c2", forest), ("c1", forest)]);
    for (n, hand) in [(1, "[$c1]"), (2, "[$c2, $c3, $c4]")] {
        let acts = format!(
            "A cast $u;\nA choose for $u choice 0 = B;\nB choose for $u choice 0 = [$c1];\nA choose for $u choice 0 = {n};"
        );
        legal(&piles, &acts, &[&format!("A.hand.objects = {hand}")]);
    }
}

/// CR 601.3, 702.180a: a card given a way to be cast from its graveyard is cast that way when it is the only one.
#[test]
fn a_card_is_cast_the_one_way_it_can_be() {
    let state = "mana A = { blue: 1, red: 2, green: 1, white: 1, colorless: 3 };\n".to_string()
        + &card("mage", "13f0863f-ae54-4bea-8f01-7f3891797577", "A", "hand")
        + &card("s", "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d", "A", "graveyard");
    let acts = format!("A cast $mage;\nA choose for $mage choice 0 = $s;\n{RESOLVE}A cast $s targeting B;");
    legal(&state, &acts, &["B.life = 18", "$s.zone = exile"]);
    illegal(&state, "A cast $s targeting B;");
}

/// CR 708.4: a card whose only way to be cast is face down is not cast so unless the case says it.
#[test]
fn a_card_is_not_cast_face_down_unsaid() {
    let state = "mana A = { colorless: 3 };\n".to_string() + &card("m", "bf84a598-12d3-406d-8eeb-40592e782b87", "A", "hand");
    illegal(&state, "A cast $m;");
}

/// CR 603.3c, 603.3d, 708.8: the mode and the target said with turning a creature up are its trigger's.
#[test]
fn turning_a_creature_up_says_what_its_trigger_does() {
    let state = "mana A = { blue: 2, white: 1, colorless: 6 };\n".to_string()
        + &card("card", "efa3e524-1591-4036-81ec-74199cee25aa", "A", "hand")
        + &format!(
            "card oracle \"{BEAR}\" as $b {{ owner = B; controller = B; zone = battlefield; counters = {{\"time\": 1}}; }}\n"
        )
        + &card("plain", BEAR, "B", "battlefield");
    let up = |of: &str| {
        format!(
            "A activate $card ability printed 1;\nA activate $card ability printed 1 hold choosing \
             {{ mode_group 1 = [mode 2]; target_group 1 = [${of}]; }};\n{RESOLVE}"
        )
    };
    legal(&state, &up("b"), &["$b.counter[\"time\"] = 3", "$card.face_down = false"]);
    illegal(&state, &up("plain"));
}

/// CR 113.10a: a slot counts the abilities one object gives another. CR 116.2c: a special action ends the one effect
/// that lasts until its cost is paid.
#[test]
fn a_given_ability_and_a_special_action_are_found() {
    let knight = card("g", "ca411184-3413-492c-ab87-08c9fa1d4806", "A", "battlefield")
        + &card("l", "bfe06fb5-83b5-4212-86f8-947dfba15b26", "A", "battlefield");
    let equip = |slot: u8| format!("A activate $l ability granted $g slot {slot} targeting $g hold;\n");
    legal(&knight, &(equip(1) + RESOLVE), &["$g.power = 7"]);
    illegal(&knight, &equip(9));
    let licid = "mana A = { black: 2 };\n".to_string()
        + &card("l", "503ddd47-4b0c-4a2a-b77a-fb321044b438", "A", "battlefield")
        + &card("h", BEAR, "A", "battlefield");
    let attach = "A activate $l ability printed 1 targeting $h;\n";
    legal(&licid, attach, &["$l.card_types = [\"Enchantment\"]"]);
    let ended = format!("{attach}A take special_action;");
    legal(&licid, &ended, &["$l.card_types = [\"Creature\"]"]);
    illegal(&licid, "A take special_action;");
}

/// CR 722.2: the ability a station card has from its first charge on is a line of its own. CR 701.40b: a
/// manifested card is turned up by its own cost. CR 707.12: a card's copies in exile have names.
#[test]
fn printed_lines_and_copies_are_counted_as_the_suite_does() {
    let ship = "mana A = { colorless: 1, red: 1 };\ncard oracle \"db0894e1-2644-48d4-8de4-8cc43e940bc1\" as $s { owner = A; controller = A; \
         zone = battlefield; counters = {\"charge\": 6}; }\n"
        .to_string()
        + &card("p", BEAR, "A", "battlefield");
    let station = "A activate $s ability printed 2 choosing { sacrifice = $p; };\nA activate $s ability printed 4;";
    legal(&ship, station, &["$s.counter[\"charge\"] = 8", "$s.power = 3"]);
    let form = "mana A = { blue: 2, green: 1, colorless: 2 };\n".to_string()
        + &card("f", "2b9384a0-db2d-49e2-b121-6b81a0d77722", "A", "hand")
        + &library(&[("m", BEAR)]);
    legal(&form, "A cast $f;\nA activate $m ability printed 1;", &["$m.face_down = false"]);
    let deluge = "mana A = { blue: 3, colorless: 6 };\n".to_string()
        + &card("b", "4457ed35-7c10-48c8-9776-456485fdf070", "B", "graveyard")
        + &card("d", "56de4cdc-4db0-48ec-8a16-f66086507233", "A", "hand");
    let copies = format!(
        "A cast $d hold targeting $b;\n{RESOLVE}A choose for $d choice 0 = $created_copy_1;\n\
         A choose for $created_copy_1 choice 0 = B;\nA choose for $d choice 0 = [];\n{RESOLVE}"
    );
    legal(&deluge, &copies, &["B.life = 17"]);
}
