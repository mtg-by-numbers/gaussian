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

/// A white instant: you gain 5 life.
const GAIN_FIVE: &str = "195837b4-e5e4-479d-8dab-6ac77f9fcd83";
/// A creature: if you would gain life, you gain that much plus 1 instead.
const GAIN_PLUS_ONE: &str = "801e55c7-f8a1-4a90-81cb-3ad7022290ba";

#[test]
fn an_unscripted_replacement_order_is_answered_before_the_next_cast() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let mut state = String::from("mana A = { white: 1, green: 1, colorless: 1 };\n");
    for i in 0..4 {
        state += &format!(
            "card oracle \"{GAIN_PLUS_ONE}\" as $k{i} {{ owner = A; controller = A; zone = battlefield; }}\n"
        );
    }
    state += &format!(
        "card oracle \"{GAIN_FIVE}\" as $one {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $two {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(&state, "A cast $one;\nA cast $two;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.life = 29", "$two.zone = battlefield"]);
}

/// A creature with "annihilator 2".
const ANNIHILATOR_TWO: &str = "597bce51-af89-4d13-9a97-667b4f4f4694";

#[test]
fn a_forced_sacrifice_choice_is_answered_when_the_fixture_scripts_none() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "card oracle \"{ANNIHILATOR_TWO}\" as $atk {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = before_current_turn; }}\n\
         card oracle \"{BEAR}\" as $one {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{BLUE_LAND}\" as $two {{ owner = B; controller = B; zone = battlefield; }}"
    );
    let (code, out) = run(&state, "A attack [$atk] at B;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$one.zone = B.graveyard", "$two.zone = B.graveyard"]);
}

#[test]
fn a_variable_on_a_spell_without_x_is_corpus_skew() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ green: 1, colorless: 1 }};\n\
         card oracle \"{BEAR}\" as $c {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(&state, "A cast $c choosing { variable x = 1; };");
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("corpus:variable-x-unused"), "{out}");
}

#[test]
fn an_aura_set_up_unattached_is_corpus_skew_once_it_dies() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "card oracle \"{UPKEEP_PAY_OR_LIFE}\" as $aura {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(&state, "A pass priority;\nA pass priority;");
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("corpus:unattached-aura"), "{out}");
}

#[test]
fn an_empty_decline_at_priority_with_no_choice_open_is_a_no_op() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!("card oracle \"{BEAR}\" as $c {{ owner = A; zone = A.hand; }}");
    let (code, out) = run(&state, "A choose for $c choice 0 = [];\nA pass priority;");
    assert_eq!(code, Code::Legal, "{out}");
    let (code, out) = run(&state, "A choose for $c choice 0 = [$c];");
    assert_eq!(code, Code::Illegal, "{out}");
}
