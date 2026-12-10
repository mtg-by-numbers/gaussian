//! The compliance-corpus adapter's engine side (docs/compliance.md) on
//! fixtures of our own, with real cards by the Oracle ids our scenarios
//! already use. Needs the pinned release (`.cards/oracle-grammar`): without
//! it each test prints why and passes, as `oracle_face` does.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A one-mana red instant that deals damage (the 614 doubler scenario's).
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// An equipment printed with a static line, then equip {1}.
const KIT: &str = "452e3f5f-ce17-4682-966b-5cc100210aee";
/// A 1/1 flier printed "keyword, keyword" on one line, then a self-pump.
const PUMP: &str = "dbdf076c-18ce-45e3-8f70-0a32391ea4b6";
/// A vanilla 2/2 green creature (the 608 scenario's).
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// An equipment that creates a 1/1 Thopter token on entry (the 701 scenario's).
const RIG: &str = "28b22709-3e69-4eb7-8a3d-b75b6e65f30e";
/// A 1-mana hybrid `{G/W}` creature (the 107.4e scenario's).
const HYBRID: &str = "b8ca5877-ac9e-4b15-8c23-c70f61b01895";
/// A basic Forest (the 205 scenario's).
const FOREST: &str = "5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier: no .cards/oracle-grammar; skipped");
    false
}

/// Runs a case, and again with `checkpoint; assert_replay;` after its
/// actions: a legal case must observe the same either way.
fn run(state: &str, actions: &str) -> (Code, String) {
    let (code, out) = run_once(state, actions);
    if code == Code::Legal {
        let (code2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
        assert_eq!(code2, code, "{again}");
        // The two directives add their own `action[N].result` lines.
        assert_eq!(
            facts(&again),
            facts(&out),
            "a checkpoint at the end changed the case"
        );
    }
    (code, out)
}

/// The observation without its per-action result lines.
fn facts(out: &str) -> Vec<&str> {
    out.lines().filter(|l| !l.starts_with("action[")).collect()
}

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.t\";\ncase = \"t\";\nrules = \"r\";\noracle = \"o\";\n\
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
fn a_cast_without_hold_resolves() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!("mana A = {{ red: 1 }};\n{}", bear("theirs", "B")),
        &format!("A cast oracle \"{JAB}\" as $jab targeting B;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 18",
            "A.spells_cast = 1",
            "$jab.zone = A.graveyard",
            "A.graveyard.objects = [$jab]",
        ],
    );
    has(
        &out,
        &[
            "$theirs.card_types = [\"Creature\"]",
            "$theirs.colors = [green]",
            "$theirs.power = 2",
        ],
    );
    has(
        &out,
        &[
            "stack.objects = []",
            "priority.holder = A",
            "action[0].result = committed",
        ],
    );
}

#[test]
fn a_held_cast_stays_on_the_stack() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        "mana A = { red: 1 };",
        &format!("A cast oracle \"{JAB}\" as $jab targeting B hold;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 20",
            "$jab.zone = stack",
            "$jab.role = spell",
            "stack.objects = [$jab]",
        ],
    );
}

#[test]
fn a_checkpoint_mid_stack_changes_nothing() {
    if !have_release() {
        return;
    }
    let state = "mana A = { red: 1 };";
    let cast = format!("A cast oracle \"{JAB}\" as $jab targeting B hold;");
    let plain = run(
        state,
        &format!("{cast}\nA pass priority;\nB pass priority;"),
    );
    let saved = run(
        state,
        &format!("{cast}\ncheckpoint;\nassert_replay;\nA pass priority;\nB pass priority;"),
    );
    assert_eq!(plain.0, Code::Legal, "{}", plain.1);
    assert_eq!(saved.0, Code::Legal, "{}", saved.1);
    assert_eq!(facts(&saved.1), facts(&plain.1));
    has(&plain.1, &["B.life = 18"]);
}

#[test]
fn combat_runs_to_its_end_unless_held() {
    if !have_release() {
        return;
    }
    let (code, out) = run(&bear("mine", "A"), "A attack [$mine] at B;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 18",
            "A.attacks_declared = 1",
            "turn.phase = postcombat_main",
            "combat.present = false",
        ],
    );
    let (code, out) = run(
        &format!("{}\n{}", bear("mine", "A"), bear("theirs", "B")),
        "A attack [$mine] at B hold;\nB block [$theirs -> $mine];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 20",
            "$mine.zone = A.graveyard",
            "$theirs.zone = B.graveyard",
        ],
    );
}

#[test]
fn refusals_carry_their_codes() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        "mana A = {};",
        &format!("A cast oracle \"{JAB}\" as $jab targeting B;"),
    );
    assert_eq!(code, Code::Illegal, "declared empty pool cannot pay: {out}");
    let (code, out) = run(
        "mana A = { blue: 1 };",
        &format!("A cast oracle \"{JAB}\" as $jab targeting B;"),
    );
    assert_eq!(code, Code::Illegal, "declared mana cannot pay red: {out}");
    let (code, out) = run(
        "mana A = { red: 2 };",
        &format!("A cast oracle \"{JAB}\" as $jab targeting B;"),
    );
    assert_eq!(
        (code, out.as_str()),
        (
            Code::Unsupported,
            "unsupported fact:mana: mana left in a pool\n"
        )
    );
    let (code, _) = run("", "A payment commit;");
    assert_eq!(code, Code::Unsupported);
    let (code, _) = answer(b"\xff");
    assert_eq!(code, Code::Invalid);
}

#[test]
fn completion_mana_supplies_exact_unique_normal_cost() {
    if !have_release() {
        return;
    }
    // Issue #3598 repro: direct cast with no state mana completes {R} (JAB deals 2 damage).
    let (code, out) = run("", &format!("A cast oracle \"{JAB}\" as $j targeting B;"));
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 18", "A.spells_cast = 1"]);

    // Generic + coloured normal cost ({1}{G}) completes as {C}{G} and leaves an empty pool.
    let (code, out) = run("", &format!("A cast oracle \"{BEAR}\" as $b;"));
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["$b.zone = battlefield", "$b.power = 2", "A.spells_cast = 1"],
    );

    // State mana is per caster: B declaring empty mana does not stop A's hand cast.
    let hand_jab =
        format!("mana B = {{}};\ncard oracle \"{JAB}\" as $j {{ owner = A; zone = hand; }}");
    let (code, out) = run(&hand_jab, "A cast $j targeting B;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 18", "$j.zone = A.graveyard"]);

    // Two casts in sequence each receive their exact cost without surplus.
    let (code, out) = run(
        "",
        &format!("A cast oracle \"{JAB}\" as $j targeting B;\nA cast oracle \"{BEAR}\" as $b;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["B.life = 18", "$b.zone = battlefield", "A.spells_cast = 2"],
    );

    // Hybrid cost ({G/W}) has no unique mana payment, so completion supplies nothing.
    let (code, out) = run("", &format!("A cast oracle \"{HYBRID}\" as $h;"));
    assert_eq!(code, Code::Illegal, "hybrid cost is not unique: {out}");

    // Mana already in the pool from an earlier mana ability is not topped up by completion.
    let forest = format!(
        "card oracle \"{FOREST}\" as $f {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(
        &forest,
        &format!("A activate $f ability printed 1;\nA cast oracle \"{JAB}\" as $j targeting B;"),
    );
    assert_eq!(
        code,
        Code::Illegal,
        "non-empty pool from mana ability must not trigger completion: {out}"
    );
}

#[test]
fn capabilities_name_the_corpus_pin_by_default() {
    let caps = gx_scenario::vizier::capabilities();
    if std::env::var_os("GX_VIZIER_RULES").is_none() {
        let rules = gx_oracle::vizier::CORPUS_RULES;
        assert!(
            caps.contains(&format!("\"rules_release\":\"{rules}\"")),
            "{caps}"
        );
    }
    if std::env::var_os("GX_VIZIER_ORACLE").is_none() {
        let oracle = gx_oracle::vizier::CORPUS_ORACLE;
        assert!(
            caps.contains(&format!("\"oracle_release\":\"{oracle}\"")),
            "{caps}"
        );
    }
}

#[test]
fn ability_printed_counts_every_printed_ability() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 1 }};\ncard oracle \"{KIT}\" as $kit {{ owner = A; controller = A; \
         zone = battlefield; }}\n{}",
        bear("wearer", "A")
    );
    let (code, out) = run(
        &state,
        "A activate $kit ability printed 2 targeting $wearer;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$wearer.power = 4"]);
    let (code, out) = run(
        &state,
        "A activate $kit ability printed 1 targeting $wearer;",
    );
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("action:ability-kind"), "{out}");
}

#[test]
fn a_line_of_keywords_is_one_printed_line() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ white: 2 }};\ncard oracle \"{PUMP}\" as $bird {{ owner = A; controller = A; \
         zone = battlefield; }}"
    );
    let (code, out) = run(&state, "A activate $bird ability printed 2;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$bird.power = 3"]);
}

#[test]
fn empty_attack_and_block_pass_when_no_declaration_is_offered() {
    if !have_release() {
        return;
    }
    // CR 509.1: defender has no creature able to block, so the engine poses no declaration.
    let (code, out) = run(&bear("b", "A"), "A attack [$b] at B hold;\nB block [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 18", "turn.phase = postcombat_main"]);

    let (code, out) = run(
        &bear("b", "A"),
        "A attack [$b] at B hold;\nB block [] hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 20",
            "turn.step = declare_blockers",
            "priority.holder = A",
        ],
    );

    // Non-empty block when no creature can block is illegal (and stops at the step, not game over).
    let tapped_b = format!(
        "card oracle \"{BEAR}\" as $c {{ owner = B; controller = B; zone = battlefield; \
         tapped = true; controlled_since = before_current_turn; }}"
    );
    let (code, out) = run(
        &format!("{}\n{tapped_b}", bear("b", "A")),
        "A attack [$b] at B hold;\nB block [$c -> $b];",
    );
    assert_eq!(code, Code::Illegal, "{out}");
    assert!(
        out.contains("no blockers declaration"),
        "expected step stop, got: {out}"
    );

    // CR 508.8: no attackers declared skips declare blockers; empty block passes, non-empty fails.
    let (code, out) = run(&bear("b", "A"), "A attack [] at B hold;\nB block [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 20", "turn.phase = postcombat_main"]);

    let (code, out) = run(
        &format!("{}\n{}", bear("b", "A"), bear("c", "B")),
        "A attack [] at B hold;\nB block [$c -> $b];",
    );
    assert_eq!(code, Code::Illegal, "{out}");
    assert!(
        out.contains("no blockers declaration"),
        "expected step stop, got: {out}"
    );

    // Active player has no creature able to attack: empty attack passes, non-empty fails.
    let (code, out) = run("", "A attack [] at B;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 20",
            "A.attacks_declared = 0",
            "turn.phase = postcombat_main",
        ],
    );

    let (code, out) = run("", "A attack [] at B hold;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["turn.step = declare_attackers", "priority.holder = A"],
    );

    let sick_a = format!(
        "card oracle \"{BEAR}\" as $b {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = current_turn; }}"
    );
    let (code, out) = run(&sick_a, "A attack [$b] at B;");
    assert_eq!(code, Code::Illegal, "{out}");
    assert!(
        out.contains("no attackers declaration"),
        "expected step stop, got: {out}"
    );
}

/// A sorcery that destroys every creature of the type its caster chooses
/// as it resolves (the 607 scenario's).
const TYPE_WIPE: &str = "f3f01fe8-0a2c-4afa-94d2-268d27c0d252";
/// A 1/1 Elf (the 607 scenario's).
const ELF: &str = "68954295-54e3-4303-a6bc-fc4547a4e3a3";

#[test]
fn a_creature_type_word_answers_a_choice() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ black: 1, colorless: 4 }};\n{}\ncard oracle \"{ELF}\" as $elf {{ owner = B; \
         controller = B; zone = battlefield; controlled_since = before_current_turn; }}",
        bear("bear", "B")
    );
    let (code, out) = run(
        &state,
        &format!("A cast oracle \"{TYPE_WIPE}\" as $wipe;\nA choose for $wipe choice 0 = Elf;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["$elf.zone = B.graveyard", "$bear.zone = battlefield"],
    );
}

#[test]
fn an_open_decision_reports_suspended() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!("{}\n{}", bear("mine", "A"), bear("theirs", "B")),
        "A attack [$mine] at B hold;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_blockers",
            "priority.available = false",
            "action[0].result = committed",
            "action[1].result = committed",
            "action[2].result = suspended",
        ],
    );
    assert!(
        !out.contains("= pending;"),
        "observation must not report pending:\n{out}"
    );
}

#[test]
fn objects_state_their_current_name() {
    if !have_release() {
        return;
    }
    let dir = gx_front::ogram::default_dir().expect("release dir");
    let rel = gx_front::ogram::Release::open(&dir).expect("release");
    let idx = gx_front::lower::index::Index::open(&rel).expect("index");
    let bear_name = idx.name_of(BEAR).expect("bear in release");
    let rig_name = idx.name_of(RIG).expect("rig in release");

    let (code, out) = run(&bear("b", "A"), "A pass priority;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$b.name = \""), "{out}");
    has(&out, &[&format!("$b.name = \"{bear_name}\"")]);

    // A created token states its CR 111.4 name alongside the permanent that made it.
    let (code, out) = run(
        "mana A = { colorless: 1, white: 1 };",
        &format!("A cast oracle \"{RIG}\" as $rig;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            &format!("$rig.name = \"{rig_name}\""),
            "$created_token_1.name = \"Thopter Token\"",
        ],
    );
}

/// An artifact creature with a graveyard trigger: whenever a Gate you control
/// enters, you may put this card on top of your library (the 113.6b scenario's).
const GATE_HULK: &str = "386c5895-9713-4c28-9ba8-8ca0caa06c13";
/// A Gate land (the 113.6b scenario's).
const GATE: &str = "ad1712d8-809f-410c-8b91-ffe6fb8a69a1";
/// An artifact creature with an enters trigger: you may pay 2 life
/// (the 601.2c reflexive-payment scenario's).
const MAY_PAY_ETB: &str = "b46351cf-73c7-493c-b8a7-5d7bedc8b205";
/// A creature with an enters trigger: you may exile target creature card from
/// a graveyard; if you do, gain 2 life (the 601.2c may-exile scenario's).
const MAY_EXILE_ETB: &str = "bba44fad-b3ca-4892-b7d1-2d03478062af";
/// A 2/2 artifact creature with cascade, mana value 3 (the 702.85a scenario's).
const CASCADE: &str = "2afbaa9a-c171-4a8b-90f3-5250d8498356";
/// A vanilla mana value 3 creature (the 702.85a scenario's).
const ELK: &str = "03ce2235-50d9-4f67-b588-166b9b37c664";
/// A vanilla mana value 2 creature (the 702.85a scenario's).
const FOX: &str = "008290c2-499d-425b-9a6c-c4aeb47c33ff";

#[test]
fn a_yes_no_trigger_accepts_boolean_or_its_source() {
    if !have_release() {
        return;
    }
    let state = format!(
        "card oracle \"{GATE_HULK}\" as $yard {{ owner = A; zone = A.graveyard; }}\n\
         card oracle \"{GATE}\" as $gate {{ owner = A; zone = A.hand; }}"
    );
    let trigger = "A play $gate;\nA pass priority;\nB pass priority;";

    // CR 603.5: boolean true accepts and false declines.
    let (code, out) = run(
        &state,
        &format!("{trigger}\nA choose for $yard choice 0 = true;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$yard.zone = A.library"]);

    let (code, out) = run(
        &state,
        &format!("{trigger}\nA choose for $yard choice 0 = false;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$yard.zone = A.graveyard"]);

    // CR 603.5: naming the decision's own source maps to yes.
    let (code, out) = run(
        &state,
        &format!("{trigger}\nA choose for $yard choice 0 = $yard;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$yard.zone = A.library"]);

    let (code, out) = run(
        &state,
        &format!("{trigger}\nA choose for $yard choice 0 = [$yard];"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$yard.zone = A.library"]);

    // An unrelated object is not accepted at a yes/no decision.
    let (code, out) = run(
        &state,
        &format!("{trigger}\nA choose for $yard choice 0 = $gate;"),
    );
    assert_eq!(code, Code::Illegal, "{out}");

    // CR 603.5: an enters trigger with an optional payment accepts its source or boolean,
    // and the following target choice (not a yes/no decision) still takes its target object.
    let etb_state = format!(
        "mana A = {{ black: 3 }};\n\
         card oracle \"{MAY_PAY_ETB}\" as $c {{ owner = A; zone = A.hand; }}\n{}",
        bear("b", "B")
    );
    let finish = "A choose for $c choice 1 = $b;\nA pass priority;\nB pass priority;";
    let (code, out) = run(
        &etb_state,
        &format!("A cast $c;\nA choose for $c choice 0 = $c;\n{finish}"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.life = 18", "$b.power = 1"]);

    let (code, out) = run(
        &etb_state,
        &format!("A cast $c;\nA choose for $c choice 0 = true;\n{finish}"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.life = 18", "$b.power = 1"]);

    let (code, out) = run(&etb_state, "A cast $c;\nA choose for $c choice 0 = false;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.life = 20", "$b.power = 2"]);

    let (code, out) = run(&etb_state, "A cast $c;\nA choose for $c choice 0 = $b;");
    assert_eq!(code, Code::Illegal, "{out}");

    // CR 603.5: a targeted "you may" trigger accepts its source or its sole
    // target, and refuses another graveyard card.
    let exile_state = format!(
        "mana A = {{ black: 4 }};\n\
         card oracle \"{MAY_EXILE_ETB}\" as $imp {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $h1 {{ owner = B; zone = B.graveyard; }}\n\
         card oracle \"{BEAR}\" as $h2 {{ owner = B; zone = B.graveyard; }}"
    );
    let targeted = "A cast $imp;\nA choose for $imp choice 0 = $h1;\n\
                    A pass priority;\nB pass priority;";
    let (code, out) = run(
        &exile_state,
        &format!("{targeted}\nA choose for $imp choice 1 = $h1;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$h1.zone = exile", "A.life = 22"]);

    let (code, out) = run(
        &exile_state,
        &format!("{targeted}\nA choose for $imp choice 1 = $imp;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$h1.zone = exile", "A.life = 22"]);

    let (code, out) = run(
        &exile_state,
        &format!("{targeted}\nA choose for $imp choice 1 = $h2;"),
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn a_cascade_yes_no_accepts_the_only_offered_object() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ green: 1, blue: 1, colorless: 1 }};\n\
         card oracle \"{CASCADE}\" as $c {{ owner = A; zone = A.hand; }}\n\
         zone A.library bottom_to_top {{\n\
           card oracle \"{FOX}\" as $fox;\n\
           card oracle \"{ELK}\" as $elk;\n\
         }}"
    );

    // CR 702.85a: naming the single exiled card offered to cast maps to yes.
    let (code, out) = run(&state, "A cast $c;\nA choose for $c choice 0 = $fox;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$fox.zone = stack", "$elk.zone = A.library"]);

    let (code, out) = run(&state, "A cast $c;\nA choose for $c choice 0 = [$fox];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$fox.zone = stack", "$elk.zone = A.library"]);

    // Boolean true still works.
    let (code, out) = run(&state, "A cast $c;\nA choose for $c choice 0 = true;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$fox.zone = stack", "$elk.zone = A.library"]);

    // A passed-over exiled card (not offered to cast) is refused.
    let (code, out) = run(&state, "A cast $c;\nA choose for $c choice 0 = $elk;");
    assert_eq!(code, Code::Illegal, "{out}");

    // Boolean false declines (single library card so random bottom needs no draw).
    let one = format!(
        "mana A = {{ green: 1, blue: 1, colorless: 1 }};\n\
         card oracle \"{CASCADE}\" as $c {{ owner = A; zone = A.hand; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{FOX}\" as $fox; }}"
    );
    let (code, out) = run(&one, "A cast $c;\nA choose for $c choice 0 = false;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$fox.zone = A.library"]);
}

/// A one-mana blue instant that returns a target creature to its owner's hand.
const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";
/// A four-mana black sorcery that returns a target creature card from its
/// caster's graveyard to the battlefield.
const YARD_RISE: &str = "bb95db4d-5017-4121-bf79-d68476602d8c";
/// A two-mana green sorcery that returns a target card from its caster's
/// graveyard to its owner's hand.
const YARD_PICK: &str = "e6e4a8bd-5c40-4654-8de1-0da9afed90fd";

#[test]
fn a_fixture_alias_follows_its_card_through_zone_changes() {
    if !have_release() {
        return;
    }
    // CR 400.7: cast a creature, bounce it, cast it again under the same alias.
    let (code, out) = run(
        &format!(
            "mana A = {{ green: 2, colorless: 2, blue: 1 }};\n\
             card oracle \"{BEAR}\" as $b {{ owner = A; zone = A.hand; }}"
        ),
        &format!("A cast $b;\nA cast oracle \"{BOUNCE}\" as $bounce targeting $b;\nA cast $b;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$b.zone = battlefield",
            "$b.role = permanent",
            "$b.controlled_since = 1",
            "$bounce.zone = A.graveyard",
            "A.spells_cast = 3",
            "battlefield.identity_epoch = 0",
            "A.hand.identity_epoch = 0",
        ],
    );

    // CR 400.7a: bouncing and recasting a damaged, tapped permanent resets its
    // object state while zone identity epochs remain readable as separate facts.
    let (code, out) = run(
        &format!(
            "mana A = {{ green: 1, colorless: 1, blue: 1 }};\n\
             card oracle \"{BEAR}\" as $b {{ owner = A; controller = A; zone = battlefield; \
             tapped = true; damage = 1; controlled_since = before_current_turn; }}"
        ),
        &format!("A cast oracle \"{BOUNCE}\" as $bounce targeting $b;\nA cast $b;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$b.zone = battlefield",
            "$b.tapped = false",
            "$b.damage = 0",
            "$b.controlled_since = 1",
            "battlefield.identity_epoch = 0",
        ],
    );

    // Killed to the graveyard, returned to the battlefield, and targeted again.
    let (code, out) = run(
        &format!(
            "mana A = {{ red: 1, black: 1, colorless: 3, blue: 1 }};\n{}",
            bear("b", "A")
        ),
        &format!(
            "A cast oracle \"{JAB}\" as $jab targeting $b;\n\
             A cast oracle \"{YARD_RISE}\" as $rise targeting $b;\n\
             A cast oracle \"{BOUNCE}\" as $bounce targeting $b;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$b.zone = A.hand",
            "$jab.zone = A.graveyard",
            "$rise.zone = A.graveyard",
            "$bounce.zone = A.graveyard",
            "A.graveyard.identity_epoch = 0",
        ],
    );

    // Spell card moved hand -> stack -> graveyard, returned to hand, and recast.
    let (code, out) = run(
        &format!(
            "mana A = {{ red: 2, green: 1, colorless: 1 }};\n\
             card oracle \"{JAB}\" as $jab {{ owner = A; zone = A.hand; }}"
        ),
        &format!(
            "A cast $jab targeting B;\n\
             A cast oracle \"{YARD_PICK}\" as $pick targeting $jab;\n\
             A cast $jab targeting B;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 16",
            "A.spells_cast = 3",
            "$jab.zone = A.graveyard",
            "$pick.zone = A.graveyard",
            "A.graveyard.identity_epoch = 0",
        ],
    );
}
