//! The compliance adapter's numbered and boolean choice answers, translated
//! to the engine's numbering (CR 105.1, 608.2d, 700.2a, 702.123a, 702.136a).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A creature with riot (cost `{R}{G}`), a 2/2.
const RIOT: &str = "1003304f-af01-4235-af82-6ef901bd00bf";
/// A creature with fabricate 1 (cost four generic and one white), a 2/2.
const FABRICATE: &str = "b5f35577-3d94-4835-bfca-3090cb0c63ff";
/// A land that enters tapped and chooses a colour as it enters.
const COLOUR_LAND: &str = "2ac34f3e-822d-4fde-99ca-a31c4d9503fd";
/// A creature that untaps a land.
const UNTAPPER: &str = "53929852-6359-4e7a-8f2c-a5954c76ffcc";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_choice: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.choice\";\ncase = \"choice\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn has(out: &str, facts: &[&str]) {
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn riot(choice: u8) -> (Code, String) {
    run(
        &format!(
            "mana A = {{ red: 1, green: 1 }};\n\
             card oracle \"{RIOT}\" as $subject {{ owner = A; zone = hand; }}"
        ),
        &format!(
            "A cast $subject hold;\nA pass priority; B pass priority;\n\
             A choose for $subject choice 0 = {choice};"
        ),
    )
}

#[test]
fn riot_answer_counts_counters() {
    if !have_release() {
        return;
    }
    let (code, out) = riot(1);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$subject.counter[\"+1/+1\"] = 1", "$subject.power = 3"]);
    let (code, out) = riot(0);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$subject.power = 2"]);
    assert!(!out.contains("$subject.counter"), "{out}");
}

#[test]
fn riot_haste_lets_the_creature_attack() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!(
            "mana A = {{ red: 1, green: 1 }};\n\
             card oracle \"{RIOT}\" as $subject {{ owner = A; zone = hand; }}"
        ),
        "A cast $subject hold;\nA pass priority; B pass priority;\n\
         A choose for $subject choice 0 = 0;\nA attack [$subject] at B hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$subject.tapped = true"]);
}

#[test]
fn option_list_true_is_the_first_arm() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 4, white: 2 }};\n\
         card oracle \"{FABRICATE}\" as $counters {{ owner = A; zone = hand; }}"
    );
    let (code, out) = run(&state, "A cast $counters;\nA choose for $counters choice 0 = true;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$counters.counter[\"+1/+1\"] = 1", "$counters.power = 3"]);
    let (code, out) = run(&state, "A cast $counters;\nA choose for $counters choice 0 = false;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$counters.power = 2"]);
    assert!(!out.contains("$counters.counter"), "{out}");
}

#[test]
fn entry_colour_answer_is_one_based() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!(
            "card oracle \"{COLOUR_LAND}\" as $subject {{ owner = A; zone = A.hand; }}\n\
             card oracle \"{UNTAPPER}\" as $dryad {{ owner = A; zone = battlefield; \
             controlled_since = before_current_turn; }}"
        ),
        "A play $subject;\nA choose for $subject choice 0 = 2;\n\
         A activate $dryad ability printed 1 targeting $subject;\n\
         A activate $subject ability printed 3;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.mana[0].kind = blue", "A.mana[0].amount = 1"]);
}
