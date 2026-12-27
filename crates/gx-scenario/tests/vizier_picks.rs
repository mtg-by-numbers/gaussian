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
    // An untapped creature can't be untapped: only the first word can name something to do.
    let state = state.replace("tapped = true", "tapped = false");
    for (answers, fact) in [
        ("A choose for $c choice 0 = true;", "$bear.tapped = true"),
        ("A choose for $c choice 0 = false;", "$bear.tapped = false"),
        ("A choose for $c choice 0 = false;\nA choose for $c choice 0 = false;", "$bear.tapped = false"),
        ("A cancel decision;", "$bear.tapped = false"),
    ] {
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
    let (code, out) = run(&state, "A pass priority;\nA choose for $c choice 0 = [];");
    assert_eq!(code, Code::Legal, "{out}");
    let (code, out) = run(&state, "A choose for $c choice 0 = [$c];");
    assert_eq!(code, Code::Illegal, "{out}");
}

/// A creature with madness {2}{B}.
const MADNESS_CREATURE: &str = "378110e9-62d6-4dcf-a2e3-813081c82ec4";
/// A sorcery that creates two tokens, with madness {2}{B}.
const MADNESS_SORCERY: &str = "0abc993b-18c7-4bb8-aa58-0d06a41cb48f";
/// A modal black instant whose mode 1 makes target player discard a card.
const MODAL_DISCARD: &str = "8866272d-89cb-478c-82ae-20e1d510eab7";
/// An artifact creature with a `{2}, {Q}` counter-adding activation (printed 2).
const UNTAP_ACTIVATOR: &str = "e26f7255-8b18-47d6-aafa-22ca22c35d2e";
/// A blue sorcery: proliferate, then draw a card.
const PROLIFERATE_DRAW: &str = "2fc6de19-9d04-422b-90bc-eee2f9f8c84c";
/// A modal green instant whose mode 2 destroys target enchantment.
const MODAL_ENCHANT_DESTROY: &str = "fa99cf82-ebf1-4526-ab9c-b24eb2970f2a";
/// An Aura enchanting a creature.
const CREATURE_AURA: &str = "5f5e0b10-c8cf-450c-bfd3-bcb0528ec330";
/// A green creature with converge and no `{X}` in its mana cost.
const CONVERGE_CREATURE: &str = "ac87cc33-4a71-471b-917d-6a92721ea0b9";

#[test]
fn opponent_turn_madness_wrong_pass_order_is_corpus_skew() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    for mad in [MADNESS_CREATURE, MADNESS_SORCERY] {
        let state = format!(
            "turn {{ number = 2; active = B; phase = precombat_main; step = none; }}\n\
             priority {{ holder = B; }}\n\
             mana A = {{ black: 1, colorless: 2 }};\n\
             mana B = {{ black: 1 }};\n\
             card oracle \"{mad}\" as $mad {{ owner = A; zone = A.hand; }}\n\
             card oracle \"{MODAL_DISCARD}\" as $disc {{ owner = B; zone = B.hand; }}"
        );
        // Fixture assumes CR 117.3c (caster A passes first); CR 117.3b gives active player B priority.
        let (code, out) = run(
            &state,
            "B cast $disc targeting A choosing { mode_group 1 = [mode 1]; };\n\
             A choose for $mad choice 0 = true;\n\
             A pass priority;\n\
             B pass priority;",
        );
        assert_eq!(code, Code::Unsupported, "{out}");
        assert!(out.contains("corpus:madness-turn-priority"), "{out}");

        // CR-compliant order (active player B passes first) stays legal and resolves.
        let (code, out) = run(
            &state,
            "B cast $disc targeting A choosing { mode_group 1 = [mode 1]; };\n\
             A choose for $mad choice 0 = true;\n\
             B pass priority;\n\
             A pass priority;",
        );
        assert_eq!(code, Code::Legal, "{out}");
        has(&out, &["stack.objects = []"]);
    }

    // Unrelated wrong-player pass on opponent's turn stays illegal.
    let plain = format!(
        "turn {{ number = 2; active = B; phase = precombat_main; step = none; }}\n\
         priority {{ holder = B; }}\n\
         card oracle \"{BEAR}\" as $b {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(&plain, "A pass priority;");
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn negative_untap_symbol_activation_boundary_is_corpus_skew() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // Untapped creature cannot pay `{Q}` (CR 107.6).
    let untapped = format!(
        "mana A = {{ colorless: 2 }};\n\
         card oracle \"{UNTAP_ACTIVATOR}\" as $c {{ owner = A; controller = A; \
         zone = battlefield; controlled_since = before_current_turn; }}"
    );
    let (code, out) = run(&untapped, "A activate $c ability printed 2;");
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("corpus:untap-symbol-negative"), "{out}");

    // Summoning-sick tapped creature cannot pay `{Q}` (CR 107.6, 302.6).
    let sick = format!(
        "mana A = {{ colorless: 2 }};\n\
         card oracle \"{UNTAP_ACTIVATOR}\" as $c {{ owner = A; controller = A; \
         zone = battlefield; tapped = true; controlled_since = current_turn; }}"
    );
    let (code, out) = run(&sick, "A activate $c ability printed 2;");
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("corpus:untap-symbol-negative"), "{out}");

    // Tapped and not summoning-sick activates legally with `{2}`.
    let legal = format!(
        "mana A = {{ colorless: 2 }};\n\
         card oracle \"{UNTAP_ACTIVATOR}\" as $c {{ owner = A; controller = A; \
         zone = battlefield; tapped = true; controlled_since = before_current_turn; }}"
    );
    let (code, out) = run(&legal, "A activate $c ability printed 2;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$c.tapped = false", "$c.counter[\"+1/+1\"] = 1"]);

    // Tapped and not summoning-sick without mana stays illegal.
    let broke = format!(
        "mana A = {{}};\n\
         card oracle \"{UNTAP_ACTIVATOR}\" as $c {{ owner = A; controller = A; \
         zone = battlefield; tapped = true; controlled_since = before_current_turn; }}"
    );
    let (code, out) = run(&broke, "A activate $c ability printed 2;");
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn unmarked_proliferate_choice_is_corpus_skew() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 1, colorless: 1 }};\n\
         card oracle \"{PROLIFERATE_DRAW}\" as $p {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $draw {{ owner = A; zone = A.library; }}\n\
         card oracle \"{BEAR}\" as $marked {{ owner = A; controller = A; zone = battlefield; \
         counters = {{\"+1/+1\": 1}}; }}\n\
         card oracle \"{BEAR}\" as $plain {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $yard {{ owner = A; zone = A.graveyard; }}"
    );
    for picks in ["[$plain]", "[$marked, $plain]", "$plain", "[B]"] {
        let (code, out) = run(
            &state,
            &format!("A cast $p;\nA choose for $p choice 0 = {picks};"),
        );
        assert_eq!(code, Code::Unsupported, "{picks}\n{out}");
        assert!(out.contains("corpus:proliferate-unmarked"), "{picks}\n{out}");
    }

    // Choosing a marked permanent stays legal.
    let (code, out) = run(&state, "A cast $p;\nA choose for $p choice 0 = [$marked];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$marked.counter[\"+1/+1\"] = 2", "$draw.zone = A.hand"]);

    // Choosing an off-battlefield card or duplicate marked permanent stays illegal.
    for bad in ["[$yard]", "[$marked, $marked]"] {
        let (code, out) = run(&state, &format!("A cast $p;\nA choose for $p choice 0 = {bad};"));
        assert_eq!(code, Code::Illegal, "{bad}\n{out}");
    }
}

#[test]
fn modal_cast_targeting_unattached_aura_and_converge_x_are_corpus_skew() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let aura_state = format!(
        "mana A = {{ green: 1, colorless: 1 }};\n\
         card oracle \"{MODAL_ENCHANT_DESTROY}\" as $s {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{CREATURE_AURA}\" as $aura {{ owner = B; controller = B; zone = battlefield; }}"
    );
    let (code, out) = run(
        &aura_state,
        "A cast $s targeting $aura choosing { mode_group 1 = [mode 2]; };",
    );
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("corpus:unattached-aura"), "{out}");

    let converge_state = format!(
        "mana A = {{ green: 1, colorless: 2 }};\n\
         card oracle \"{CONVERGE_CREATURE}\" as $c {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(&converge_state, "A cast $c choosing { variable x = 1; };");
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("corpus:variable-x-unused"), "{out}");
}
