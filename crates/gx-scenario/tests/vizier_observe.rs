//! Observation tests for the compliance-corpus adapter: combat stages and
//! mana pool units (docs/compliance.md#observations).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A one-mana red instant that deals damage (the 614 doubler scenario's).
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// A vanilla 2/2 green creature (the 608 scenario's).
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_observe: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.obs\";\ncase = \"obs\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn bear(alias: &str, seat: &str) -> String {
    format!(
        "card oracle \"{BEAR}\" as ${alias} {{ owner = {seat}; controller = {seat}; zone = battlefield; \
         controlled_since = before_current_turn; }}"
    )
}

fn has(out: &str, facts: &[&str]) {
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

#[test]
fn combat_stage_tracks_each_combat_step_and_omits_outside_combat() {
    if !have_release() {
        return;
    }
    // Outside combat: combat.stage is absent.
    let (code, out) = run(&bear("a", "A"), "A pass priority;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(
        !out.contains("combat.stage"),
        "combat.stage must be omitted outside combat:\n{out}"
    );

    // Held after declaring attackers: attackers_declared.
    let (code, out) = run(&bear("a", "A"), "A attack [$a] at B hold;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_attackers",
            "combat.stage = attackers_declared",
        ],
    );

    // Passed into declare_blockers with no blockers declared yet: attackers_declared.
    let (code, out) = run(
        &bear("a", "A"),
        "A attack [$a] at B hold;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_blockers",
            "combat.stage = attackers_declared",
        ],
    );

    // Passed into declare_blockers waiting on B's blocker choice: attackers_declared.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_blockers",
            "combat.stage = attackers_declared",
        ],
    );

    // Held after declaring blockers: blockers_declared.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nB block [$b -> $a] hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_blockers",
            "combat.stage = blockers_declared",
        ],
    );

    // Passed from blockers_declared into combat_damage: damage.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nB block [$b -> $a] hold;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["turn.step = combat_damage", "combat.stage = damage"],
    );

    // Passed from combat_damage into end_of_combat: complete.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nB block [$b -> $a] hold;\nA pass priority;\nB pass priority;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["turn.step = end_of_combat", "combat.stage = complete"],
    );

    // Unheld attack settles past end_of_combat into postcombat_main: stage omitted.
    let (code, out) = run(&bear("a", "A"), "A attack [$a] at B;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["turn.phase = postcombat_main", "combat.present = false"],
    );
    assert!(
        !out.contains("combat.stage"),
        "combat.stage must be omitted after combat ends:\n{out}"
    );
}

#[test]
fn mana_pool_observation_emits_remaining_unrestricted_units() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        "mana A = { white: 1, red: 2, colorless: 3 };",
        &format!("A cast oracle \"{JAB}\" as $j targeting B;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 18",
            "A.mana[0].kind = white",
            "A.mana[0].amount = 1",
            "A.mana[0].snow = false",
            "A.mana[0].restrictions = []",
            "A.mana[0].riders = []",
            "A.mana[0].expires = step",
            "A.mana[1].kind = red",
            "A.mana[1].amount = 1",
            "A.mana[2].kind = colorless",
            "A.mana[2].amount = 3",
        ],
    );
    assert!(
        !out.contains("A.mana[3]"),
        "unexpected 4th mana cell:\n{out}"
    );
    assert!(!out.contains("B.mana[0]"), "B pool is empty:\n{out}");
}
