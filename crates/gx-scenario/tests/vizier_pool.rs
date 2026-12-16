//! Which floating mana a payment may use (docs/compliance.md#driving; CR 106.4, 601.2h).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const GREEN_LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.pool\";\ncase = \"pool\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

/// Legal, and legal again with a checkpoint and a replay, with `expected` in the facts.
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
        assert!(out.contains(&format!("{fact};\n")), "{fact} missing:\n{out}");
    }
}

fn hand(id: &str, alias: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = A.hand; }}\n")
}

#[test]
fn named_units_then_auto_pay_the_rest_from_the_pool_first() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 1, green: 1 }};\n{}\
         card oracle \"{GREEN_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}",
        hand(BEAR, "b")
    );
    check(
        &state,
        "A cast $b;\nA payment spend colorless;\nA payment auto;",
        &["$b.zone = battlefield", "$land.tapped = false"],
    );
    // Without `auto` only the named units are spent: too few is illegal.
    let floating = format!("mana A = {{ colorless: 1, green: 1 }};\n{}", hand(BEAR, "b"));
    assert_eq!(
        run_once(&floating, "A cast $b;\nA payment spend colorless;\nA payment commit;").0,
        Code::Illegal
    );
}

const RED_PUMP: &str = "10bc98b0-3fdc-46d1-8d3b-6d160e9dd62f";

#[test]
fn a_cast_keeps_the_colour_a_later_activation_needs() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1, green: 2 }};\n{}\
         card oracle \"{RED_PUMP}\" as $p {{ owner = A; controller = A; zone = battlefield; }}",
        hand(BEAR, "b")
    );
    check(
        &state,
        "A cast $b;\nA activate $p ability printed 1;",
        &["$b.zone = battlefield"],
    );
}

const RED_LAND: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";

#[test]
fn floating_mana_that_cannot_pay_is_topped_up_with_only_what_is_missing() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // A states no mana; the profile gives what a cast lacks (CR 601.2h).
    let state = format!(
        "card oracle \"{RED_LAND}\" as $m {{ owner = A; controller = A; zone = battlefield; }}\n{}",
        hand(BEAR, "b")
    );
    let acts = "A activate $m ability printed 1;\nA cast $b;";
    check(&state, acts, &["$b.zone = battlefield"]);
    let out = run_once(&state, acts).1;
    // The red unit that floated paid; the profile added no second one.
    assert!(!out.contains("A.mana[1]"), "{out}");
}

const MANA_FOR_MANA: &str = "a96814fe-dc74-4d02-a44e-f7daa794b647";

#[test]
fn a_mana_ability_that_spends_a_never_expiring_unit_does_not_pass_the_mark_on() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 1 }};\n\
         card oracle \"{MANA_FOR_MANA}\" as $w {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let acts = "A activate $w ability printed 1 producing blue;";
    check(&state, acts, &[]);
    let out = run_once(&state, acts).1;
    assert!(out.contains("A.mana[0].kind = blue;"), "{out}");
    assert!(out.contains("A.mana[0].expires = step;"), "{out}");
    assert!(!out.contains("never"), "{out}");
}

const UPKEEP_PAY_SAC: &str = "92cdcafc-ffeb-436d-b2bd-d6ad895d0e08";

#[test]
fn a_declined_payment_inside_an_attack_that_passed_the_upkeep_is_accepted_once() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    let state = format!(
        "turn {{ number = 1; active = A; phase = ending; step = end; }}\n\
         priority {{ holder = A; }}\n\
         mana B = {{ black: 1 }};\n\
         card oracle \"{UPKEEP_PAY_SAC}\" as $c {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $atk {{ owner = B; controller = B; zone = battlefield; controlled_since = before_current_turn; }}\n\
         zone B.library bottom_to_top {{ card oracle \"{BEAR}\" as $d1; card oracle \"{BEAR}\" as $d2; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{BEAR}\" as $d3; card oracle \"{BEAR}\" as $d4; }}"
    );
    let acts = "A pass priority;\nB pass priority;\nB attack [$atk] at A;\nB payment cancel;";
    check(&state, acts, &["$c.zone = B.graveyard"]);
    // Nothing was declined to accept: a second cancel is illegal.
    let twice = format!("{acts}\nB payment cancel;");
    assert_eq!(run_once(&state, &twice).0, Code::Illegal);
}

const UPKEEP_PER_ARTIFACT: &str = "7a756cd1-29a8-4edf-bb74-fbb5b4020022";
const ONE_DRAW_ARTIFACT: &str = "a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba";
const PAINFUL_COLOURLESS_LAND: &str = "23467047-6dba-4498-b783-1ebc4f74b8c2";

#[test]
fn mana_made_inside_an_open_payment_names_its_source() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 605.3a, 106.4: the land's mana is made while the upkeep payment asks;
    // the payment is then declined and the mana stays in the pool, made by the land.
    let state = format!(
        "turn {{ number = 2; active = B; phase = ending; step = end; upcoming = [A, B]; }}\n\
         priority {{ holder = B; started_with = B; passed = []; }}\n\
         card oracle \"{UPKEEP_PER_ARTIFACT}\" as $flux {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{ONE_DRAW_ARTIFACT}\" as $art {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{PAINFUL_COLOURLESS_LAND}\" as $tomb {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let acts = "B pass priority;\nA pass priority;\nA pass priority;\nB pass priority;\n\
                A activate $tomb ability printed 1;\nA payment cancel;";
    check(&state, acts, &["A.mana[0].source = $tomb", "$art.zone = A.graveyard"]);
}

const MELD_LAND: &str = "0e735ba6-7fd1-4d12-b20c-21525dc1e2b5";

#[test]
fn activating_a_meld_land_without_its_partner_does_not_meld() {
    if gx_front::ogram::default_dir().is_none() {
        return;
    }
    // CR 701.42a, 701.42b: the ability's "if" count finds no partner, so the
    // land stays on the battlefield tapped and nothing is exiled.
    let state = format!(
        "mana A = {{ red: 5 }};\n\
         card oracle \"{MELD_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = before_current_turn; }}"
    );
    check(
        &state,
        "A activate $land ability printed 3;",
        &["$land.zone = battlefield", "$land.tapped = true"],
    );
}
