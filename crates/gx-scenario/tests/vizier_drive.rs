//! Driving tests for `gx-scenario::vizier::drive`: combat settle, stack
//! resolution, yes/no decline via empty pick list, singleton self-cost
//! completion, and battlefield mana autopay (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A one-mana red instant that deals 2 damage to any target.
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// A vanilla 2/2 green creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// A one-mana blue instant that returns target creature to its owner's hand.
const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";
/// A basic blue land.
const BLUE_LAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
/// A basic red land.
const RED_LAND: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";
/// A basic black land.
const BLACK_LAND: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
/// A creature with an optional graveyard trigger on Gate entry.
const GATE_HULK: &str = "386c5895-9713-4c28-9ba8-8ca0caa06c13";
/// A Gate land.
const GATE: &str = "ad1712d8-809f-410c-8b91-ffe6fb8a69a1";
/// A mana-value-3 creature with cascade.
const CASCADE: &str = "2afbaa9a-c171-4a8b-90f3-5250d8498356";
/// A vanilla mana-value-2 creature.
const FOX: &str = "008290c2-499d-425b-9a6c-c4aeb47c33ff";
/// A card with basic landcycling `{1}{B}` as printed ability 2.
const LANDCYCLER: &str = "04ea7e88-7ea5-4b4c-9a7c-2a6ac0bc0682";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_drive: no .cards/oracle-grammar; skipped");
    false
}

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.drive\";\ncase = \"drive\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn facts(out: &str) -> Vec<&str> {
    out.lines().filter(|l| !l.starts_with("action[")).collect()
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let (code, out) = run_once(state, actions);
    if code == Code::Legal {
        let (code2, again) = run_once(state, &format!("{actions}\ncheckpoint;\nassert_replay;"));
        assert_eq!(code2, code, "{again}");
        assert_eq!(facts(&again), facts(&out), "checkpoint changed observation");
    }
    (code, out)
}

fn bear(alias: &str, seat: &str) -> String {
    format!(
        "card oracle \"{BEAR}\" as ${alias} {{ owner = {seat}; controller = {seat}; \
         zone = battlefield; controlled_since = before_current_turn; }}"
    )
}

fn has(out: &str, expected: &[&str]) {
    for f in expected {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

#[test]
fn attack_without_hold_settles_past_end_of_combat_to_main2() {
    if !have_release() {
        return;
    }
    let (code, out) = run(&bear("mine", "A"), "A attack [$mine] at B;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 18",
            "turn.phase = postcombat_main",
            "combat.present = false",
            "priority.holder = A",
        ],
    );

    // Passing out of main2 and end enters B's turn where B holds priority.
    let state = format!(
        "{}\ncard oracle \"{BEAR}\" as $draw {{ owner = B; zone = B.library; }}",
        bear("mine", "A")
    );
    let (code, out) = run(
        &state,
        "A attack [$mine] at B;\n\
         A pass priority;\nB pass priority;\n\
         A pass priority;\nB pass priority;\n\
         B pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["turn.number = 2", "turn.active_player = B"]);
}

#[test]
fn block_leaves_combat_open_for_followups_and_settles_at_end() {
    if !have_release() {
        return;
    }
    // Block as the final action settles combat past end-of-combat into main2.
    let two = format!("{}\n{}", bear("mine", "A"), bear("theirs", "B"));
    let (code, out) = run(
        &two,
        "A attack [$mine] at B hold;\nB block [$theirs -> $mine];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$mine.zone = A.graveyard",
            "$theirs.zone = B.graveyard",
            "turn.phase = postcombat_main",
            "combat.present = false",
        ],
    );

    // A combat trick after block runs before combat damage, then combat settles at end.
    let (code, out) = run(
        &format!(
            "card oracle \"{BLUE_LAND}\" as $u {{ owner = A; controller = A; zone = battlefield; }}\n\
             {two}"
        ),
        &format!(
            "A attack [$mine] at B hold;\n\
             B block [$theirs -> $mine];\n\
             A cast oracle \"{BOUNCE}\" as $b targeting $theirs;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$u.tapped = true",
            "$mine.zone = battlefield",
            "$mine.damage = 0",
            "$theirs.zone = B.hand",
            "combat.present = false",
        ],
    );

    // Three explicit pass pairs advance declare_blockers -> damage -> end_of_combat -> main2.
    let state =
        format!("{two}\ncard oracle \"{RED_LAND}\" as $land {{ owner = A; zone = A.hand; }}");
    let (code, out) = run(
        &state,
        "A attack [$mine] at B hold;\n\
         B block [$theirs -> $mine];\n\
         A pass priority;\nB pass priority;\n\
         A pass priority;\nB pass priority;\n\
         A pass priority;\nB pass priority;\n\
         A play $land;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$land.zone = battlefield",
            "turn.phase = postcombat_main",
            "combat.present = false",
        ],
    );

    // Playing a land right after block finishes combat into main2 first.
    let (code, out) = run(
        &state,
        "A attack [$mine] at B hold;\n\
         B block [$theirs -> $mine];\n\
         A play $land;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$land.zone = battlefield",
            "$mine.zone = A.graveyard",
            "$theirs.zone = B.graveyard",
            "turn.phase = postcombat_main",
        ],
    );
}

#[test]
fn non_hold_cast_resolves_underlying_stack_including_fizzle() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\nmana B = {{ blue: 1 }};\n{}",
        bear("target", "B")
    );
    let (code, out) = run(
        &state,
        &format!(
            "A cast oracle \"{JAB}\" as $spell targeting $target hold;\n\
             A pass priority;\n\
             B cast oracle \"{BOUNCE}\" as $bounce targeting $target;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$target.zone = B.hand",
            "$bounce.zone = B.graveyard",
            "$spell.zone = A.graveyard",
            "stack.objects = []",
        ],
    );
}

#[test]
fn empty_pick_list_declines_yes_no_decisions() {
    if !have_release() {
        return;
    }
    let state = format!(
        "card oracle \"{GATE_HULK}\" as $yard {{ owner = A; zone = A.graveyard; }}\n\
         card oracle \"{GATE}\" as $gate {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(
        &state,
        "A play $gate;\nA pass priority;\nB pass priority;\nA choose for $yard choice 0 = [];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$yard.zone = A.graveyard"]);

    let cascade = format!(
        "mana A = {{ green: 1, blue: 1, colorless: 1 }};\n\
         card oracle \"{CASCADE}\" as $c {{ owner = A; zone = A.hand; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{FOX}\" as $fox; }}"
    );
    let (code, out) = run(&cascade, "A cast $c;\nA choose for $c choice 0 = [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$fox.zone = A.library"]);
}

#[test]
fn singleton_self_discard_completes_landcycling() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ black: 1, colorless: 1 }};\n\
         card oracle \"{LANDCYCLER}\" as $c {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BLACK_LAND}\" as $land {{ owner = A; zone = A.library; }}"
    );
    // Picking the land completes the search, puts it in hand and shuffles the library.
    let (code, out) = run(
        &state,
        "A activate $c ability printed 2;\nA choose for $c choice 0 = $land;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$c.zone = A.graveyard",
            "$land.zone = A.hand",
            "A.library.identity_epoch = 1",
            "B.library.identity_epoch = 0",
        ],
    );

    // Declining the library search with `[]` still shuffles the library and
    // leaves the land in A's library.
    let (code, out) = run(
        &state,
        "A activate $c ability printed 2;\nA choose for $c choice 0 = [];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$c.zone = A.graveyard",
            "$land.zone = A.library",
            "A.library.identity_epoch = 1",
        ],
    );
}

#[test]
fn battlefield_mana_source_taps_to_pay_cast() {
    if !have_release() {
        return;
    }
    // Declared empty pool: autopay must tap the battlefield red land.
    let declared_empty = format!(
        "mana A = {{ colorless: 0 }};\n\
         card oracle \"{RED_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(
        &declared_empty,
        &format!("A cast oracle \"{JAB}\" as $jab targeting B;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$land.tapped = true",
            "B.life = 18",
            "$jab.zone = A.graveyard",
            "stack.objects = []",
        ],
    );

    // No declared mana, but battlefield land already pays: tap it instead of injecting pool mana.
    let undeclared = format!(
        "card oracle \"{RED_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(
        &undeclared,
        &format!("A cast oracle \"{JAB}\" as $jab targeting B;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$land.tapped = true", "B.life = 18"]);
}
