//! Payment driving tests for `gx-scenario::vizier` (docs/compliance.md#driving).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const RED_LAND: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";
const MAY_PAY_ETB: &str = "b46351cf-73c7-493c-b8a7-5d7bedc8b205";

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.pay\";\ncase = \"pay\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn check(state: &str, actions: &str, expected: &[&str]) {
    fn facts(s: &str) -> Vec<&str> {
        s.lines().filter(|l| !l.starts_with("action[")).collect()
    }
    let (code, out) = run_once(state, actions);
    assert_eq!(code, Code::Legal, "{out}");
    let (c2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
    assert_eq!(c2, Code::Legal, "{again}");
    assert_eq!(facts(&again), facts(&out), "checkpoint changed observation");
    for fact in expected {
        assert!(
            out.contains(&format!("{fact};\n")),
            "{fact} missing:\n{out}"
        );
    }
}

#[test]
fn payment_auto_cancel_spend_and_commit() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let etb = format!(
        "mana A = {{ black: 3 }};\ncard oracle \"{MAY_PAY_ETB}\" as $c {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $b {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}"
    );
    check(
        &etb,
        "A cast $c;\nA payment auto;\nA choose for $c choice 1 = $b;\nA pass priority;\nB pass priority;",
        &["A.life = 18", "$b.power = 1"],
    );
    check(
        &etb,
        "A cast $c;\nA payment cancel;",
        &["A.life = 20", "$b.power = 2"],
    );

    let pool = format!(
        "mana A = {{ red: 1, green: 1, colorless: 1 }};\n\
         card oracle \"{BEAR}\" as $b {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    let spend = "A payment spend green;\nA payment spend colorless;\nA payment commit;";
    check(
        &pool,
        &format!("A cast $b;\n{spend}\nA cast $j targeting B;"),
        &["$b.zone = battlefield", "B.life = 18"],
    );
    check(
        &pool,
        &format!(
            "A cast $b hold;\n{spend}\ncheckpoint;\nA pass priority;\nB pass priority;\nA cast $j targeting B;"
        ),
        &["$b.zone = battlefield", "B.life = 18"],
    );
    assert_eq!(
        run_once(
            &pool,
            "A cast $b;\nA payment spend green;\nA payment commit;"
        )
        .0,
        Code::Illegal
    );

    let tap = format!(
        "mana A = {{}};\n\
         card oracle \"{RED_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    check(
        &tap,
        "A cast $j targeting B;\nA payment auto;",
        &["$land.tapped = true", "B.life = 18"],
    );
    for act in ["A payment auto;", "A payment cancel;", "A payment commit;"] {
        assert_eq!(run_once(&tap, act).0, Code::Illegal, "{act}");
    }
}

#[test]
fn defs_spend_from_activate_cancel_and_sticky_mana() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let src = format!(
        "compliance = 5;\nid = \"gx.defs\";\ncase = \"d\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\ndefinitions {{}}\nstate {{\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}\n}}\n\
         actions {{\nA cast $j targeting B;\n}}\n"
    );
    assert_eq!(answer(src.as_bytes()).0, Code::Legal);

    let land = format!(
        "mana A = {{}};\ncard oracle \"{RED_LAND}\" as $m {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    check(
        &land,
        "A activate $m ability printed 1;\nA cast $j targeting B;\nA payment spend red from $m;\nA payment commit;",
        &["$m.tapped = true", "B.life = 18"],
    );
    check(
        &land,
        "A cast $j targeting B;\nA payment activate $m;\nA payment commit;",
        &["$m.tapped = true", "B.life = 18"],
    );
    assert_eq!(
        run_once(&land, "A cast $j targeting B;\nA payment activate $m;\nA payment activate $m;\nA payment commit;").0,
        Code::Illegal
    );

    let bc = format!(
        "mana A = {{ red: 1 }};\ncard oracle \"{JAB}\" as $j {{ owner = A; zone = A.hand; }}"
    );
    check(
        &bc,
        "A pass priority;\nB pass priority;\nA cast $j targeting B;",
        &["B.life = 18"],
    );
    assert_eq!(run_once(&bc, "A cancel decision;").0, Code::Illegal);

    let opt = format!(
        "mana A = {{ black: 3 }};\ncard oracle \"{MAY_PAY_ETB}\" as $c {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $b {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}"
    );
    check(
        &opt,
        "A cast $c;\nA cancel decision;",
        &["A.life = 20", "$b.power = 2"],
    );
}

const PHYREXIAN_SPELL: &str = "c17b9e5b-58b6-4ccf-8283-945ba77429e7";
const SPELL_TARGET: &str = "39780477-01ba-40c6-8fe6-2178efb10b92";

#[test]
fn a_cast_answers_a_phyrexian_symbol_with_life_when_no_mana_pays() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "player A {{ life = 20; }}\nmana A = {{ green: 0 }};\n\
         card oracle \"{SPELL_TARGET}\" as $target {{ owner = A; zone = battlefield; }}\n\
         card oracle \"{PHYREXIAN_SPELL}\" as $subject {{ owner = A; zone = A.hand; }}"
    );
    check(
        &state,
        "A cast $subject targeting $target;",
        &["A.life = 18", "$subject.zone = A.graveyard"],
    );
}

const DISENCHANT: &str = "a7e97fa9-4b72-4548-b854-5be5f18a6f1a";
const ARTIFACT: &str = "39451b4d-cd7a-40da-b457-cb51b609173f";

#[test]
fn a_cast_spends_the_colour_no_later_cast_needs() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let pool = format!(
        "mana A = {{ green: 2, white: 2 }};\n\
         card oracle \"{DISENCHANT}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{DISENCHANT}\" as $second {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{ARTIFACT}\" as $a1 {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{ARTIFACT}\" as $a2 {{ owner = B; controller = B; zone = battlefield; }}"
    );
    check(
        &pool,
        "A cast $first targeting $a1;\nA cast $second targeting $a2;",
        &[
            "$first.zone = A.graveyard",
            "$second.zone = A.graveyard",
            "$a1.zone = B.graveyard",
            "$a2.zone = B.graveyard",
        ],
    );
}
