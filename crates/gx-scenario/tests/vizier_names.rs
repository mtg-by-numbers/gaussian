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
