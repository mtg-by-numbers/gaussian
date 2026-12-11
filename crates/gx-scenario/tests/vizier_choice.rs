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

/// A creature whose entry offers an optional discard, then a draw.
const DISCARD_DRAW: &str = "a6584af7-583d-4d89-9b46-d61be8236413";
/// A filler card.
const FILLER: &str = "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24";
/// A permanent with an activated surveil 1.
const SURVEILER: &str = "58321467-41d6-4419-bcb2-cd3e60f677b3";

/// A Vehicle with crew 2 (printed ability 2).
const CART: &str = "73da9297-4c7c-4388-820f-1189b5aa0b98";
/// A 1-power creature; two crew it.
const PILOT: &str = "c623bc4b-7fc1-4bc1-84e9-71c301dd402f";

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

fn discard_draw(actions: &str) -> (Code, String) {
    run(
        &format!(
            "mana A = {{ colorless: 1, red: 1 }};\n\
             card oracle \"{DISCARD_DRAW}\" as $subject {{ owner = A; zone = hand; }}\n\
             card oracle \"{FILLER}\" as $discard {{ owner = A; zone = hand; }}\n\
             zone A.library bottom_to_top {{ card oracle \"{FILLER}\" as $draw; }}"
        ),
        actions,
    )
}

#[test]
fn optional_pick_false_declines_and_true_leaves_the_pick() {
    if !have_release() {
        return;
    }
    let (code, out) = discard_draw("A cast $subject;\nA choose for $subject choice 0 = false;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$discard.zone = A.hand", "$draw.zone = A.library"]);
    let (code, out) = discard_draw(
        "A cast $subject;\nA choose for $subject choice 0 = true;\n\
         A choose for $subject choice 0 = $discard;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$discard.zone = A.graveyard", "$draw.zone = A.hand"]);
}

#[test]
fn surveil_source_sentinel_keeps_the_card_on_top() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!(
            "card oracle \"{SURVEILER}\" as $watcher {{ owner = A; controller = A; \
             zone = battlefield; controlled_since = before_current_turn; }}\n\
             zone A.library bottom_to_top {{ card oracle \"{FILLER}\" as $bottom; \
             card oracle \"{FILLER}\" as $top; }}"
        ),
        "A activate $watcher ability printed 1;\nA choose for $watcher choice 0 = $watcher;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.library.objects = [$bottom, $top]", "$top.zone = A.library"]);
}

#[test]
fn crew_closes_its_cost_stage_with_done() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!(
            "card oracle \"{CART}\" as $cart {{ owner = A; controller = A; zone = battlefield; \
             controlled_since = before_current_turn; }}\n\
             card oracle \"{PILOT}\" as $pilot {{ owner = A; controller = A; zone = battlefield; }}\n\
             card oracle \"{PILOT}\" as $second {{ owner = A; controller = A; zone = battlefield; }}"
        ),
        "A activate $cart ability printed 2 choosing { sacrifice = $pilot; sacrifice = $second; };",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$pilot.tapped = true"]);
}

#[test]
fn commander_return_empty_list_declines() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        "mana A = { white: 1 };\n\
         card oracle \"ed66cd31-958f-4b28-82a3-e04acc819afc\" as $leader { owner = A; \
         controller = B; zone = battlefield; commander = A; }\n\
         card oracle \"b1544f21-7e98-461b-aed5-e748b0168c52\" as $remove { owner = A; zone = hand; }",
        "A cast $remove targeting $leader;\nA choose for $remove choice 0 = [];\nA pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$leader.zone = exile"]);
}

#[test]
fn forced_discard_pick_is_a_no_op_after_the_discard() {
    if !have_release() {
        return;
    }
    // "Target player discards two cards" against a two-card hand: no choice.
    let (code, out) = run(
        &format!(
            "mana A = {{ white: 1, black: 1 }};\n\
             card oracle \"670b5dfb-ffdf-43ed-acc3-855006e352fc\" as $spell {{ owner = A; zone = hand; }}\n\
             card oracle \"{FILLER}\" as $one {{ owner = B; zone = hand; }}\n\
             card oracle \"{FILLER}\" as $two {{ owner = B; zone = hand; }}"
        ),
        "A cast $spell targeting B;\nB choose for $spell choice 0 = [$one, $two];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$one.zone = B.graveyard", "$two.zone = B.graveyard"]);
}
