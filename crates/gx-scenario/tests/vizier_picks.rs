//! Choice and payment classification tests for `gx-scenario::vizier`
//! (docs/compliance.md#driving).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const BLUE_LAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
/// An aura: at the enchanted land controller's upkeep, destroy the land unless
/// that player pays {1} or 1 life.
const UPKEEP_PAY_OR_LIFE: &str = "155ee24f-a458-4df4-86d5-5eb7396ebf45";

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.ch\";\ncase = \"ch\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn has(out: &str, facts: &[&str]) {
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing:\n{out}");
    }
}

#[test]
fn one_cancel_declines_every_leg_of_an_either_or_payment() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 5 }};\n\
         card oracle \"{UPKEEP_PAY_OR_LIFE}\" as $aura {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BLUE_LAND}\" as $land {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}\n\
         card oracle \"{BEAR}\" as $bear {{ owner = B; controller = B; zone = battlefield; }}"
    );
    let pairs = "A pass priority;\nB pass priority;\n".repeat(6);
    let (code, out) = run(
        &state,
        &format!("A cast $aura targeting $land;\n{pairs}B pass priority;\nA pass priority;\nB payment cancel;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["stack.objects = []", "$land.zone = B.graveyard", "B.life = 20"]);
}

/// An instant: you may tap or untap target creature (a three-way option list).
const TAP_OR_UNTAP: &str = "773ad2ef-5acc-49ea-8d85-056330e87039";

#[test]
fn two_booleans_or_a_cancel_pick_among_tap_untap_and_decline() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 2 }};\n\
         card oracle \"{TAP_OR_UNTAP}\" as $c {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $bear {{ owner = B; controller = B; zone = battlefield; \
         controlled_since = before_current_turn; tapped = true; }}"
    );
    let cases = [
        ("A choose for $c choice 0 = false;\nA choose for $c choice 0 = true;", "$bear.tapped = false"),
        ("A choose for $c choice 0 = false;\nA choose for $c choice 0 = false;", "$bear.tapped = true"),
        ("A cancel decision;", "$bear.tapped = true"),
    ];
    for (answers, fact) in cases {
        let (code, out) = run(&state, &format!("A cast $c targeting $bear;\n{answers}"));
        assert_eq!(code, Code::Legal, "{answers}\n{out}");
        has(&out, &[fact, "stack.objects = []"]);
    }
}
