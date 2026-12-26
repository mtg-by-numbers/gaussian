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
/// A tapped dual land with Forest and Plains subtypes (non-WUBRG subtype order).
const DUAL_GW: &str = "32fb0096-546c-4633-b6e3-ba3f2d9fa49c";
/// A tapped dual land with Mountain and Plains subtypes (non-WUBRG subtype order).
const DUAL_RW: &str = "8c281ebe-d9a1-48af-b58b-19c55aa4625b";
/// A tapped dual land with Forest and Island subtypes (non-WUBRG subtype order).
const DUAL_GU: &str = "983739cd-0b36-40d9-9a03-7b6aa7ffd0df";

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

#[test]
fn non_wubrg_dual_land_intrinsic_abilities_follow_canonical_wubrg_order() {
    if !have_release() {
        return;
    }
    // Forest Plains: line 1 enters tapped, printed 2 adds {W}, printed 3 adds {G}.
    let gw = format!(
        "card oracle \"{DUAL_GW}\" as $land {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(
        &gw,
        &format!(
            "A activate $land ability printed 2;\n\
             A cast oracle \"{WHITE_ONE}\" as $w;"
        ),
    );
    assert_eq!(code, Code::Legal, "GW printed 2 should add W:\n{out}");
    has(&out, &["$land.tapped = true", "$w.zone = battlefield"]);
    let (code, out) = run(
        &gw,
        &format!(
            "A activate $land ability printed 3;\n\
             A cast oracle \"{GREEN_ONE}\" as $g;"
        ),
    );
    assert_eq!(code, Code::Legal, "GW printed 3 should add G:\n{out}");
    has(&out, &["$land.tapped = true", "$g.zone = battlefield"]);

    // Mountain Plains: line 1 enters tapped, printed 2 adds {W}, printed 3 adds {R}.
    let rw = format!(
        "card oracle \"{DUAL_RW}\" as $land {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(
        &rw,
        &format!(
            "A activate $land ability printed 2;\n\
             A cast oracle \"{WHITE_ONE}\" as $w;"
        ),
    );
    assert_eq!(code, Code::Legal, "RW printed 2 should add W:\n{out}");
    has(&out, &["$land.tapped = true", "$w.zone = battlefield"]);
    let (code, out) = run(
        &rw,
        &format!(
            "A activate $land ability printed 3;\n\
             A cast oracle \"{JAB}\" as $jab targeting B;"
        ),
    );
    assert_eq!(code, Code::Legal, "RW printed 3 should add R:\n{out}");
    has(&out, &["$land.tapped = true", "B.life = 18"]);

    // Forest Island: line 1 enters tapped, printed 2 adds {U}, printed 3 adds {G}.
    let gu = format!(
        "card oracle \"{DUAL_GU}\" as $land {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $bear {{ owner = B; controller = B; zone = battlefield; \
         controlled_since = before_current_turn; }}"
    );
    let (code, out) = run(
        &gu,
        &format!(
            "A activate $land ability printed 2;\n\
             A cast oracle \"{BOUNCE}\" as $b targeting $bear;"
        ),
    );
    assert_eq!(code, Code::Legal, "GU printed 2 should add U:\n{out}");
    has(&out, &["$land.tapped = true", "$bear.zone = B.hand"]);
    let (code, out) = run(
        &gu,
        &format!(
            "A activate $land ability printed 3;\n\
             A cast oracle \"{GREEN_ONE}\" as $g;"
        ),
    );
    assert_eq!(code, Code::Legal, "GU printed 3 should add G:\n{out}");
    has(&out, &["$land.tapped = true", "$g.zone = battlefield"]);

    // Explicit `producing` colour checks also agree with WUBRG numbering.
    let (code, out) = run(&gw, "A activate $land ability printed 2 producing green;");
    assert_eq!(code, Code::Illegal, "GW printed 2 is W, not G:\n{out}");
    let (code, out) = run(&gw, "A activate $land ability printed 3 producing white;");
    assert_eq!(code, Code::Illegal, "GW printed 3 is G, not W:\n{out}");
}

/// A land whose second line is `{G/W}, {T}: Add {G}{G}, {G}{W}, or {W}{W}.`
const FILTER_LAND: &str = "61b85077-64aa-4bcc-890d-2d88da9543c0";

/// CR 106.1, 605.1a: `mode_group 1 = [mode M]` on a mana ability of several outputs is
/// the M-th output as printed, whichever colour pays the hybrid symbol (CR 107.4e).
#[test]
fn a_mode_of_a_mana_ability_is_its_output_in_printed_order() {
    if !have_release() {
        return;
    }
    for paid in ["green", "white"] {
        for (mode, want) in [
            (1, &["A.mana[0].kind = green", "A.mana[0].amount = 2"][..]),
            (2, &["A.mana[0].amount = 1", "A.mana[1].amount = 1"]),
            (3, &["A.mana[0].kind = white", "A.mana[0].amount = 2"]),
        ] {
            let state = format!(
                "mana A = {{ {paid}: 1 }};\n\
                 card oracle \"{FILTER_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}"
            );
            let act = format!(
                "A activate $land ability printed 2 choosing {{ mode_group 1 = [mode {mode}]; }};"
            );
            let (code, out) = run(&state, &act);
            assert_eq!(code, Code::Legal, "{paid} {mode}: {out}");
            has(&out, want);
        }
    }
}
