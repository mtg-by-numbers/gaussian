//! `ability printed 1` on a face-down permanent turns it face up
//! (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Manifests the top card, and manifests dread.
const MANIFEST: &str = "0f5b79ca-9f80-420b-a6c5-bb2a9a95c7e7";
const DREAD: &str = "df5a66d1-61f6-44d9-b464-3ee739e78dce";
/// A creature card to turn up, and a card that is no creature.
const CREATURE: &str = "b58722c5-84f2-43c2-be7e-3577c2f2a60a";
const OTHER: &str = "3212e47a-5492-4c50-9d4a-6ea562f1a6e1";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_turn_up: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.up\";\ncase = \"up\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = library; }}\n")
}

/// CR 701.40b: a manifested creature card turns up for its mana cost.
#[test]
fn a_manifested_creature_turns_up() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ white: 1, colorless: 3 }};\n{}",
        card("subject", CREATURE)
    );
    let actions = format!("A cast oracle \"{MANIFEST}\" as $spell;\n");
    let (code, out) = run(
        &state,
        &format!("{actions}A activate $subject ability printed 1;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$subject.face_down = false;\n"), "{out}");
    // The control: nothing turns it up by itself.
    let (code, out) = run(&state, &actions);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$subject.face_down = true;\n"), "{out}");
}

/// CR 701.40b: after manifest dread too, and a card that is no creature has no
/// way up, which stays illegal.
#[test]
fn only_a_creature_card_turns_up() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ white: 1, green: 1, colorless: 6 }};\n\
         zone A.library bottom_to_top {{\ncard oracle \"{OTHER}\" as $other;\n\
         card oracle \"{CREATURE}\" as $creature;\n}}"
    );
    for (pick, code_wanted) in [("creature", Code::Legal), ("other", Code::Illegal)] {
        let actions = format!(
            "A cast oracle \"{DREAD}\" as $spell;\n\
             A choose for $spell choice 0 = ${pick};\nA activate ${pick} ability printed 1;"
        );
        let (code, out) = run(&state, &actions);
        assert_eq!(code, code_wanted, "{pick}\n{out}");
    }
}
