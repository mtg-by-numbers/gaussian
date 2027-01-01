//! Combat damage assigned for the attackers in another order than the engine
//! asks (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A plain 2/2.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_assign_order: no .cards/oracle-grammar; skipped");
    false
}

/// Two attackers, each blocked by two, then `actions`.
fn run(actions: &str) -> (Code, String) {
    let card = |alias: &str, owner: char| {
        format!(
            "card oracle \"{BEAR}\" as ${alias} {{ owner = {owner}; controller = {owner}; \
             controlled_since = before_current_turn; zone = battlefield; }}\n"
        )
    };
    let state: String = ["a", "b"]
        .map(|x| card(x, 'A'))
        .into_iter()
        .chain(["w", "x", "y", "z"].map(|x| card(x, 'B')))
        .collect();
    let src = format!(
        "compliance = 5;\nid = \"gx.order\";\ncase = \"order\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}}}\nactions {{\n\
         A attack [$a, $b] at B hold;\nB block [$w -> $a, $x -> $a, $y -> $b, $z -> $b];\n\
         {actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

const FIRST: &str = "A assign combat_damage from $a = [$w: 2, $x: 0];";
const SECOND: &str = "A assign combat_damage from $b = [$y: 0, $z: 2];";

/// CR 510.1: the assignments are announced together, so either may be written
/// first, and each still reaches its own attacker's blockers.
#[test]
fn either_order_is_taken() {
    if !have_release() {
        return;
    }
    for actions in [format!("{FIRST}\n{SECOND}"), format!("{SECOND}\n{FIRST}")] {
        let (code, out) = run(&actions);
        assert_eq!(code, Code::Legal, "{actions}\n{out}");
        for dead in ["w", "z"] {
            assert!(out.contains(&format!("${dead}.zone = B.graveyard;\n")), "{out}");
        }
        for alive in ["x", "y"] {
            assert!(out.contains(&format!("${alive}.zone = battlefield;\n")), "{out}");
        }
    }
}

/// CR 510.1c: a held assignment is still read; one whose total the engine is never shown, and one the engine is never
/// asked for is not passed over.
#[test]
fn a_held_assignment_is_not_dropped() {
    if !have_release() {
        return;
    }
    let short = "A assign combat_damage from $b = [$y: 0, $z: 1];";
    let (code, out) = run(&format!("{short}\n{FIRST}"));
    assert_eq!(code, Code::Unsupported, "{out}");
    let (code, out) = run(&format!("{SECOND}\nA pass priority;"));
    assert_eq!(code, Code::Unsupported, "{out}");
    let (code, out) = run(&format!("{SECOND}\n{SECOND}"));
    assert_eq!(code, Code::Illegal, "{out}");
}
