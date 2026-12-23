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

/// CR 113.10a, 702.21a: a granted ward is the first granted line, the mana
/// ability after it the second.
#[test]
fn a_granted_ward_counts_as_a_line() {
    legal(
        "mana A = { green: 4 }; mana B = { red: 1, colorless: 2 }; card oracle \
         \"523cca7d-7d21-45de-b82d-58e777bf7f72\" as $target { owner = A; controller = A; zone = \
         battlefield; controlled_since = before_current_turn; } card oracle \
         \"aa6c4079-72e1-4b2e-bd26-9399298c6105\" as $aura { owner = A; controller = A; zone = \
         hand; }",
        "A cast $aura targeting $target; A activate $target ability printed 2 choosing { \
         mode_group 1 = [mode 1]; } A cast oracle \"9a02a9a7-39d9-4763-85d3-747a0540b60b\" as \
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
