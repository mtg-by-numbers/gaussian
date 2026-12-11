//! Settling tests for `gx-scenario::vizier::drive`: what a non-`hold` action
//! leaves on the stack and in combat mid-case (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A one-mana red instant that deals 2 damage to any target.
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// A vanilla 2/2 green creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// A card with basic landcycling `{1}{B}` as printed ability 2.
const LANDCYCLER: &str = "04ea7e88-7ea5-4b4c-9a7c-2a6ac0bc0682";
/// A creature whose printed ability 2 removes three counters to create a 1/1 token.
const MAKER: &str = "46abaabe-7015-4d82-a5aa-2706b1f51bed";

/// A creature with a cast trigger that targets a creature.
const VISITOR: &str = "0629747e-8dd8-4150-95ee-9d860264ccb0";
/// A one-mana green enchantment with no cast-time choices.
const RUNE: &str = "0c2841bb-038c-4fbf-8360-bc0a1522b58d";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_settle: no .cards/oracle-grammar; skipped");
    false
}

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.drive\";\ncase = \"drive\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn facts(out: &str) -> Vec<&str> {
    out.lines().filter(|l| !l.starts_with("action[")).collect()
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let (code, out) = run_once(state, actions);
    if code == Code::Legal {
        let (code2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
        assert_eq!(code2, code, "{again}");
        assert_eq!(facts(&again), facts(&out), "checkpoint changed observation");
    }
    (code, out)
}

fn bear(alias: &str, seat: &str) -> String {
    format!(
        "card oracle \"{BEAR}\" as ${alias} {{ owner = {seat}; controller = {seat}; \
         zone = battlefield; controlled_since = before_current_turn; }}"
    )
}

fn has(out: &str, expected: &[&str]) {
    for f in expected {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

#[test]
fn non_hold_activation_settles_the_whole_stack() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{MAKER}\" as $maker {{ owner = A; controller = A; zone = battlefield; counters = {{\"spore\": 6}}; }}\n\
         card oracle \"{JAB}\" as $spell {{ owner = A; zone = A.hand; }}"
    );
    // The last action: the held spell under the activation resolves too.
    let (code, out) = run(
        &state,
        "A cast $spell targeting B hold;\nA activate $maker ability printed 2 creating $tok;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["$tok.zone = battlefield", "$spell.zone = A.graveyard", "B.life = 18", "stack.objects = []"],
    );

    // Mid-case: the next pass pair then ends the phase instead of resolving the spell.
    let (code, out) = run(
        &state,
        "A cast $spell targeting B hold;\nA activate $maker ability printed 2;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 18", "stack.objects = []", "turn.phase = combat"]);
}

#[test]
fn non_hold_cast_settles_held_spells_beneath_it() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 2 }};\n\
         card oracle \"{JAB}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{JAB}\" as $second {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(
        &state,
        "A cast $first targeting B hold;\nA cast $second targeting B;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 16", "stack.objects = []", "turn.phase = combat"]);
}

#[test]
fn non_hold_combat_actions_settle_combat_mid_case() {
    if !have_release() {
        return;
    }
    // A trick cast in declare-attackers runs combat to main2 before the next action.
    let cast_state = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{JAB}\" as $jab {{ owner = A; zone = A.hand; }}\n{}",
        bear("mine", "A")
    );
    let (code, out) = run(
        &cast_state,
        "A attack [$mine] at B hold;\nA cast $jab targeting B;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 16", "turn.phase = ending"]);

    // A non-mana activation in declare-blockers does the same.
    let state = format!(
        "mana A = {{ black: 1, colorless: 1 }};\n\
         card oracle \"{LANDCYCLER}\" as $c {{ owner = A; zone = A.hand; }}\n{}\n{}",
        bear("mine", "A"),
        bear("theirs", "B")
    );
    let (code, out) = run(
        &state,
        "A attack [$mine] at B hold;\nB block [$theirs -> $mine];\n\
         A activate $c ability printed 2;\nA choose for $c choice 0 = [];\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$mine.zone = A.graveyard", "combat.present = false", "turn.phase = ending"]);
}

#[test]
fn an_attack_after_combat_has_passed_waits_for_the_actors_next_turn() {
    if !have_release() {
        return;
    }
    let state = format!(
        "{}\ncard oracle \"{BEAR}\" as $da {{ owner = A; zone = A.library; }}\n\
         card oracle \"{BEAR}\" as $db {{ owner = B; zone = B.library; }}",
        bear("mine", "A")
    );
    let (code, out) = run(
        &state,
        "A attack [$mine] at B;\nA attack [$mine] at B;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["turn.number = 3", "B.life = 16", "turn.phase = postcombat_main"]);
}

#[test]
fn a_cast_trigger_choice_resumes_settling_the_non_hold_cast() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ green: 2 }};\n\
         card oracle \"{VISITOR}\" as $v {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{RUNE}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{RUNE}\" as $second {{ owner = A; zone = A.hand; }}"
    );
    // A sorcery-speed cast after the trigger's target is chosen needs an empty stack.
    let (code, out) = run(
        &state,
        "A cast $first;\nA choose for $v choice 0 = $v;\nA cast $second;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$first.zone = battlefield", "$second.zone = stack"]);
}
