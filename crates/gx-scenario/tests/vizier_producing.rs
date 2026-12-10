//! The compliance adapter's `producing <colour>` activation modifier
//! (CR 106.1, 605.1a, 605.3a), on fixtures of our own using Oracle ids our
//! scenarios already use. Needs the pinned release (`.cards/oracle-grammar`):
//! without it each test prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A one-mana red instant that deals 2 damage (the 614 doubler scenario's).
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// A one-mana blue instant that bounces a creature (from vizier.rs).
const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";
/// A one-mana white creature (already used in scenarios/).
const WHITE_ONE: &str = "09cc0faa-71d7-428b-9fc4-5ba09e244e89";
/// A one-mana green creature (the 607 scenario's).
const GREEN_ONE: &str = "68954295-54e3-4303-a6bc-fc4547a4e3a3";
/// A one-mana colourless artifact (the 113.10a scenario's).
const RING: &str = "6ad8011d-3471-4369-9d68-b264cc027487";
/// A vanilla 2/2 green creature (the 608 scenario's).
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// A basic green land (the 205 scenario's).
const GREEN_LAND: &str = "5f0d3be8-e63e-4ade-ae58-6b0c14f2ce6d";
/// A dual land with line 1 enters tapped, line 2 `{T}: Add {W} or {U}.` (the 113.6b scenario's).
const DUAL_GATE: &str = "ad1712d8-809f-410c-8b91-ffe6fb8a69a1";
/// A land with line 1 `{T}: Add {C}.` and line 2 restricted any-colour mana (the 106.6 scenario's).
const COLOURLESS_LAND: &str = "acc9c16a-5e72-43bd-87e1-56a16aa892f5";
/// A permanent granting controlled creatures `{T}: Add one mana of any color.` (the 113.10a scenario's).
const CREATURE_GRANT: &str = "043f869d-b11c-4c0d-9591-2bf0df7bde55";
/// A permanent granting controlled lands `{T}: Add one mana of any color.` (the 113.10a scenario's).
const LAND_GRANT: &str = "139b098c-d4be-4dca-9bde-9eb8ea97c7bf";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_producing: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.t\";\ncase = \"t\";\nrules = \"r\";\noracle = \"o\";\n\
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

#[test]
fn printed_dual_mana_ability_selects_the_requested_colour() {
    if !have_release() {
        return;
    }
    let state = format!(
        "card oracle \"{DUAL_GATE}\" as $gate {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $bear {{ owner = B; controller = B; zone = battlefield; \
         controlled_since = before_current_turn; }}"
    );

    // Selecting blue pays a {U} spell and leaves an empty pool.
    let (code, out) = run(
        &state,
        &format!(
            "A activate $gate ability printed 2 producing blue;\n\
             A cast oracle \"{BOUNCE}\" as $b targeting $bear;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$gate.tapped = true", "$bear.zone = B.hand"]);

    // Selecting white pays a {W} spell and leaves an empty pool.
    let (code, out) = run(
        &state,
        &format!(
            "A activate $gate ability printed 2 producing white;\n\
             A cast oracle \"{WHITE_ONE}\" as $w;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$gate.tapped = true", "$w.zone = battlefield"]);

    // Requesting a colour the dual ability cannot produce is illegal.
    for bad in ["red", "black", "green", "colorless"] {
        let (code, out) = run(
            &state,
            &format!("A activate $gate ability printed 2 producing {bad};"),
        );
        assert_eq!(code, Code::Illegal, "{bad}: {out}");
    }
}

#[test]
fn printed_single_type_mana_ability_checks_producing_colour() {
    if !have_release() {
        return;
    }
    let state = format!(
        "card oracle \"{COLOURLESS_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{GREEN_LAND}\" as $green {{ owner = A; controller = A; zone = battlefield; }}"
    );

    // {T}: Add {C} accepts producing colorless and rejects a colour.
    let (code, out) = run(
        &state,
        &format!(
            "A activate $land ability printed 1 producing colorless;\n\
             A cast oracle \"{RING}\" as $r;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$land.tapped = true", "$r.zone = battlefield"]);

    let (code, out) = run(&state, "A activate $land ability printed 1 producing blue;");
    assert_eq!(code, Code::Illegal, "{out}");

    // Basic green land accepts producing green and rejects red.
    let (code, out) = run(
        &state,
        &format!(
            "A activate $green ability printed 1 producing green;\n\
             A cast oracle \"{GREEN_ONE}\" as $g;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$green.tapped = true", "$g.zone = battlefield"]);

    let (code, out) = run(&state, "A activate $green ability printed 1 producing red;");
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn granted_any_colour_mana_ability_selects_colour_and_rejects_colorless() {
    if !have_release() {
        return;
    }
    // Granted on a vanilla creature (0 printed lines, granted at printed 1).
    let creature_state = format!(
        "card oracle \"{CREATURE_GRANT}\" as $grant {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $bear {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = before_current_turn; }}"
    );
    let (code, out) = run(
        &creature_state,
        &format!(
            "A activate $bear ability printed 1 producing red;\n\
             A cast oracle \"{JAB}\" as $jab targeting B;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$bear.tapped = true", "B.life = 18"]);

    let (code, out) = run(
        &creature_state,
        "A activate $bear ability printed 1 producing colorless;",
    );
    assert_eq!(code, Code::Illegal, "any-colour refuses colorless: {out}");

    // Summoning-sick creature still cannot tap for its granted mana ability.
    let sick_state = format!(
        "card oracle \"{CREATURE_GRANT}\" as $grant {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $bear {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = current_turn; }}"
    );
    let (code, out) = run(
        &sick_state,
        "A activate $bear ability printed 1 producing red;",
    );
    assert_eq!(code, Code::Illegal, "summoning sickness enforced: {out}");

    // Granted on a basic land (1 intrinsic line, granted at printed 2).
    let land_state = format!(
        "card oracle \"{LAND_GRANT}\" as $grant {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{GREEN_LAND}\" as $green {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(
        &land_state,
        &format!(
            "A activate $green ability printed 2 producing red;\n\
             A cast oracle \"{JAB}\" as $jab targeting B;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$green.tapped = true", "B.life = 18"]);

    let (code, out) = run(
        &land_state,
        "A activate $green ability printed 2 producing colorless;",
    );
    assert_eq!(
        code,
        Code::Illegal,
        "granted any-colour refuses colorless: {out}"
    );
}
