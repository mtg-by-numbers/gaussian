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

/// An instant (cost `{2}{R}`) that deals 2 damage to any target, with rebound.
const ECHO: &str = "056c3b7d-b603-40b8-8404-18c2eb7e7129";

/// A Vehicle with crew 2 (printed ability 2).
const CART: &str = "73da9297-4c7c-4388-820f-1189b5aa0b98";
/// A 1-power creature; two crew it.
const PILOT: &str = "c623bc4b-7fc1-4bc1-84e9-71c301dd402f";

/// A spell that manifests dread (CR 701.62a); with one card in the library the
/// engine manifests it without a choice.
const DREAD: &str = "df5a66d1-61f6-44d9-b464-3ee739e78dce";
/// The sole library card the dread manifests.
const DREAD_CARD: &str = "3212e47a-5492-4c50-9d4a-6ea562f1a6e1";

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

/// Casts the rebound spell at B, plays on to the trigger at A's next upkeep and
/// runs `then` as it resolves.
fn rebound(then: &str) -> (Code, String) {
    run(
        &format!(
            "mana A = {{ red: 1, colorless: 2 }};\n\
             card oracle \"{ECHO}\" as $echo {{ owner = A; zone = hand; }}\n\
             card oracle \"{FILLER}\" as $draw {{ owner = B; zone = library; }}"
        ),
        &format!(
            "A cast $echo targeting B;\nA attack [] at B;\nB attack [] at A;\n\
             B pass priority;\nA pass priority;\nB pass priority;\nA pass priority;\n\
             A pass priority;\nB pass priority;\n{then}"
        ),
    )
}

/// The rebound card is the source of its trigger and the one card on the pick
/// list: naming it casts it, and only an empty answer declines
/// (CR 608.2d, 702.88a).
#[test]
fn a_source_on_its_own_pick_list_is_a_pick() {
    if !have_release() {
        return;
    }
    let (code, out) = rebound(
        "A choose for $echo choice 0 = $echo;\nA choose for $echo choice 0 = B;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$echo.zone = A.graveyard", "B.life = 16"]);
    let (code, out) = rebound("A choose for $echo choice 0 = [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$echo.zone = exile", "B.life = 18"]);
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

/// A two-mana black creature: when it enters, each opponent discards a card.
const ENTRY_EACH_DISCARD: &str = "2f807301-37df-4724-871a-08e3512b07b3";
/// An adventure card whose adventure face amasses 2.
const ADVENTURE_AMASS: &str = "27e17542-549b-4c05-8091-c10a245c916b";
/// A 1/1 changeling creature (counts as an Army on the battlefield).
const CHANGELING_ARMY: &str = "d50b1d2e-1825-432a-ab73-068fdc356f50";
/// A one-mana red instant that deals 2 damage to any target.
const BURN: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";

#[test]
fn apnap_discard_accepts_forced_and_empty_seats_alongside_real_choice() {
    if !have_release() {
        return;
    }
    let header = format!(
        "mana A = {{ colorless: 1, black: 1 }};\n\
         card oracle \"{ENTRY_EACH_DISCARD}\" as $rat {{ owner = A; zone = hand; }}"
    );
    let h = |a, p| format!("card oracle \"{FILLER}\" as ${a} {{ owner = {p}; zone = hand; }}");
    // B has 1 card (auto-picked in APNAP round) while C decides among 2.
    let s1 = format!("{header}\n{}\n{}\n{}", h("b1", "B"), h("c1", "C"), h("c2", "C"));
    let (code, out) = run(&s1, "A cast $rat;\nB choose for $rat choice 0 = [$b1];\nC choose for $rat choice 0 = [$c1];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$b1.zone = B.graveyard", "$c1.zone = C.graveyard", "$c2.zone = C.hand"]);

    // B has 0 cards (skipped in APNAP round) while C decides among 2.
    let s2 = format!("{header}\n{}\n{}", h("c1", "C"), h("c2", "C"));
    let (code, out) = run(&s2, "A cast $rat;\nB choose for $rat choice 0 = [];\nC choose for $rat choice 0 = [$c1];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$c1.zone = C.graveyard", "$c2.zone = C.hand"]);

    // B decides among 2 while C has 1 card (auto-discarded); repeating B's pick is illegal.
    let s3 = format!("{header}\n{}\n{}\n{}", h("b1", "B"), h("b2", "B"), h("c1", "C"));
    let (code, out) = run(&s3, "A cast $rat;\nB choose for $rat choice 0 = [$b1];\nC choose for $rat choice 0 = [$c1];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$b1.zone = B.graveyard", "$b2.zone = B.hand", "$c1.zone = C.graveyard"]);
    assert_eq!(run(&s3, "A cast $rat;\nB choose for $rat choice 0 = [$b1];\nB choose for $rat choice 0 = [$b1];").0, Code::Illegal);
}

#[test]
fn adventure_amass_and_two_army_choice_and_negative_priority_choose() {
    if !have_release() {
        return;
    }
    let adv = format!(
        "mana A = {{ colorless: 1, black: 1 }};\n\
         card oracle \"{ADVENTURE_AMASS}\" as $adv {{ owner = A; zone = hand; }}"
    );
    let cast = "A cast $adv choosing { mode_group 1 = [mode 2]; };";
    let (code, out) = run(&adv, &format!("{cast}\nA choose for $adv choice 0 = $created_token_1;"));
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$adv.zone = exile", "$created_token_1.counter[\"+1/+1\"] = 2"]);

    // Two existing Armies pose a real choice; repeating the pick at priority is illegal.
    let two = format!(
        "{adv}\n\
         card oracle \"{CHANGELING_ARMY}\" as $a1 {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{CHANGELING_ARMY}\" as $a2 {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(&two, &format!("{cast}\nA choose for $adv choice 0 = $a1;"));
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$a1.counter[\"+1/+1\"] = 2"]);
    assert!(!out.contains("$a2.counter"), "{out}");
    assert_eq!(run(&two, &format!("{cast}\nA choose for $adv choice 0 = $a1;\nA choose for $adv choice 0 = $a1;")).0, Code::Illegal);

    // Unrelated choose at priority (cast spell, or empty list before any resolution) is illegal.
    let burn = format!("mana A = {{ red: 1 }};\ncard oracle \"{BURN}\" as $jab {{ owner = A; zone = hand; }}");
    assert_eq!(run(&burn, "A cast $jab targeting B;\nA choose for $jab choice 0 = $jab;").0, Code::Illegal);
    assert_eq!(run(&burn, "B choose for $jab choice 0 = [];").0, Code::Illegal);
}

#[test]
fn a_dread_pick_of_the_sole_library_card_is_taken_once() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 1, green: 1 }};\n\
         card oracle \"{DREAD}\" as $spell {{ owner = A; zone = hand; }}\n\
         card oracle \"{DREAD_CARD}\" as $first {{ owner = A; zone = library; }}"
    );
    let pick = "A cast $spell;\nA choose for $spell choice 0 = $first;";
    let (code, out) = run(&state, pick);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$first.zone = battlefield"]);
    // The pick is spent: repeating it at priority is not an answer.
    assert_eq!(run(&state, &format!("{pick}\nA choose for $spell choice 0 = $first;")).0, Code::Illegal);
    // A card nobody manifested is no pick.
    assert_eq!(run(&state, "A cast $spell;\nA choose for $spell choice 0 = $spell;").0, Code::Illegal);
}

/// A card with dredge 3 (CR 702.52a).
const DREDGER: &str = "64446130-46d0-4129-a718-ed6a04218100";

#[test]
fn a_boolean_answers_an_optional_dredge() {
    if !have_release() {
        return;
    }
    let state = format!(
        "turn {{ number = 2; active = A; phase = beginning; step = upkeep; upcoming = [B, A]; }}\n\
         card oracle \"{DREDGER}\" as $dredge {{ owner = A; zone = graveyard; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{FILLER}\" as $c0; \
             card oracle \"{FILLER}\" as $c1; card oracle \"{FILLER}\" as $c2; \
             card oracle \"{FILLER}\" as $top; }}"
    );
    let go = |answer: &str| {
        run(&state, &format!("A pass priority;\nB pass priority;\nA choose for $dredge choice 0 = {answer};"))
    };
    // `true` dredges: the card returns and the top three are milled (CR 702.52a).
    let (code, out) = go("true");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$dredge.zone = A.hand", "$top.zone = A.graveyard", "$c0.zone = A.library"]);
    // `false` declines: the draw is the top card and the dredge card stays.
    let (code, out) = go("false");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$dredge.zone = A.graveyard", "$top.zone = A.hand"]);
}

/// A creature whose entry deals 5 damage divided among up to three targets.
const DIVIDER: &str = "699bc130-2f1f-4bc8-a25f-9329e40efbb1";
/// A 1-toughness creature.
const SMALL: &str = "b40c5f3e-7080-4828-9215-79727c7a911f";

#[test]
fn a_division_names_the_targets_and_their_shares_of_a_trigger() {
    if !have_release() {
        return;
    }
    let state = format!(
        "turn {{ number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n\
         mana A = {{ red: 4, colorless: 12 }};\n\
         card oracle \"{DIVIDER}\" as $subject {{ owner = A; zone = hand; }}\n\
         card oracle \"{SMALL}\" as $small {{ owner = B; controller = B; zone = battlefield; }}"
    );
    let go = |split: &str| {
        run(&state, &format!("A cast $subject;\nA choose for $subject choice 0 = division {split};\nA pass priority;\nB pass priority;"))
    };
    // The share goes to the target named (CR 601.2d, 603.3d, 120.3).
    let (code, out) = go("[$small: 2, B: 3]");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$small.zone = B.graveyard", "B.life = 17"]);
    // Shares that do not total the divided amount are no answer.
    assert_eq!(go("[$small: 1, B: 3]").0, Code::Illegal);
    // No target takes the whole division.
    let (code, out) = go("[]");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$small.zone = battlefield", "B.life = 20"]);
}
