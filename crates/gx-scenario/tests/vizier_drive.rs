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
/// A 1/1 flier with a `{W}{W}` self-pump as printed ability 2.
const PUMP: &str = "dbdf076c-18ce-45e3-8f70-0a32391ea4b6";
/// A creature whose printed ability 2 removes three counters to create a 1/1 token.
const MAKER: &str = "46abaabe-7015-4d82-a5aa-2706b1f51bed";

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

#[test]
fn mana_ability_and_non_hold_activation_preserve_held_stack() {
    if !have_release() {
        return;
    }
    // Activating a mana ability between two held casts keeps the first spell on the stack.
    let mana_between = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{RED_LAND}\" as $land {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $first {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{JAB}\" as $second {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(
        &mana_between,
        "A cast $first targeting B hold;\n\
         A activate $land ability printed 1;\n\
         A cast $second targeting B hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$land.tapped = true",
            "$first.zone = stack",
            "$second.zone = stack",
            "stack.objects = [$first, $second]",
            "B.life = 20",
        ],
    );

    // Opponent activating a mana ability while a held spell is on the stack preserves priority.
    let opp_mana = format!(
        "mana A = {{ red: 1 }};\n\
         mana B = {{}};\n\
         card oracle \"{BLUE_LAND}\" as $land {{ owner = B; controller = B; zone = battlefield; }}\n\
         card oracle \"{JAB}\" as $spell {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BOUNCE}\" as $reply {{ owner = B; zone = B.hand; }}\n\
         {}",
        bear("target", "B")
    );
    let (code, out) = run(
        &opp_mana,
        "A cast $spell targeting $target hold;\n\
         A pass priority;\n\
         B activate $land ability printed 1;\n\
         B cast $reply targeting $target hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$land.tapped = true",
            "$target.zone = battlefield",
            "stack.objects = [$spell, $reply]",
        ],
    );

    // A non-hold non-mana activation settles the whole stack, held spells included.
    let act_above_held = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{MAKER}\" as $maker {{ owner = A; controller = A; zone = battlefield; counters = {{\"spore\": 6}}; }}\n\
         card oracle \"{JAB}\" as $spell {{ owner = A; zone = A.hand; }}"
    );
    let (code, out) = run(
        &act_above_held,
        "A cast $spell targeting B hold;\n\
         A activate $maker ability printed 2 creating $tok;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$tok.zone = battlefield",
            "$spell.zone = A.graveyard",
            "stack.objects = []",
            "B.life = 18",
        ],
    );
}

#[test]
fn settle_end_finishes_combat_from_declare_attackers() {
    if !have_release() {
        return;
    }
    // Non-hold pump activation during declare-attackers resolves and finishes combat to main2.
    let pump_state = format!(
        "mana A = {{ white: 2 }};\n\
         card oracle \"{PUMP}\" as $attacker {{ owner = A; controller = A; \
         zone = battlefield; controlled_since = before_current_turn; }}"
    );
    let (code, out) = run(
        &pump_state,
        "A attack [$attacker] at B hold;\n\
         A activate $attacker ability printed 2;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 17",
            "turn.phase = postcombat_main",
            "combat.present = false",
        ],
    );

    // Non-hold cast during declare-attackers resolves and finishes combat to main2.
    let cast_state = format!(
        "mana A = {{ red: 1 }};\n\
         card oracle \"{JAB}\" as $jab {{ owner = A; zone = A.hand; }}\n\
         {}",
        bear("mine", "A")
    );
    let (code, out) = run(
        &cast_state,
        "A attack [$mine] at B hold;\n\
         A cast $jab targeting B;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 16",
            "turn.phase = postcombat_main",
            "combat.present = false",
        ],
    );

    // A held cast during declare-attackers keeps combat open in declare-attackers.
    let (code, out) = run(
        &cast_state,
        "A attack [$mine] at B hold;\n\
         A cast $jab targeting B hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 20",
            "turn.step = declare_attackers",
            "stack.objects = [$jab]",
        ],
    );
}

#[test]
fn attackers_and_blockers_declare_in_either_written_order() {
    if !have_release() {
        return;
    }
    // The engine takes attackers in ascending slot order (CR 508.1a); a case
    // may write them either way round, and every ordering must be legal.
    let state = format!(
        "{}\n{}\n{}\n{}",
        bear("one", "A"),
        bear("two", "A"),
        bear("x", "B"),
        bear("y", "B")
    );
    for (atk, blk) in [
        ("[$one, $two]", "[$x -> $one, $y -> $two]"),
        ("[$two, $one]", "[$y -> $two, $x -> $one]"),
        ("[$two, $one]", "[$x -> $one, $y -> $two]"),
    ] {
        let (code, out) = run(
            &state,
            &format!("A attack {atk} at B hold;\nB block {blk};"),
        );
        assert_eq!(code, Code::Legal, "{atk} {blk}\n{out}");
        has(&out, &["$one.zone = A.graveyard", "$x.zone = B.graveyard"]);
    }
}

/// An aura: whenever enchanted creature becomes tapped, its controller draws.
const TAP_AURA: &str = "9c3d2e1f-a5da-47f4-aea8-5861ef7e1b90";
/// A creature with a `{T}: add` mana ability.
const TAP_MANA_CREATURE: &str = "d3039b42-25d5-4fe2-955a-0d910d7395bd";

#[test]
fn mana_ability_leaves_the_trigger_it_caused_on_the_stack() {
    if !have_release() {
        return;
    }
    // CR 605.3b, 117.5: tapping the enchanted creature for mana puts the aura's
    // trigger on the stack; a non-hold activation must not resolve it.
    let state = format!(
        "mana A = {{ blue: 5 }};\n\
         card oracle \"{TAP_AURA}\" as $aura {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{TAP_MANA_CREATURE}\" as $host {{ owner = B; controller = B; zone = battlefield; \
         controlled_since = before_current_turn; }}\n\
         card oracle \"{BEAR}\" as $draw {{ owner = A; zone = A.library; }}"
    );
    let (code, out) = run(
        &state,
        "A cast $aura targeting $host;\nA pass priority;\nB activate $host ability printed 1;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(
        out.contains("stack.objects = [") && !out.contains("stack.objects = []"),
        "{out}"
    );
    has(&out, &["$host.tapped = true", "$draw.zone = A.library"]);

    // As the case's last action, the same activation settles what it triggered.
    let (code, out) = run(
        &state,
        "A cast $aura targeting $host;\nA pass priority;\nB activate $host ability printed 1;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["stack.objects = []", "$draw.zone = A.hand"]);
}

/// Two keywords on their own lines, then an activated ability.
const SEPARATE_KEYWORDS: &str = "755ab107-0f65-4536-aa4b-8e9d35a9e524";
/// A comma-joined keyword line, then a mana ability.
const JOINED_KEYWORDS: &str = "8ca3852a-fa37-46ef-a74d-3c7487ae50fc";

#[test]
fn printed_ability_numbers_follow_the_text_lines() {
    if !have_release() {
        return;
    }
    let on_bf = |id: &str| {
        format!(
            "card oracle \"{id}\" as $c {{ owner = A; controller = A; zone = battlefield; \
             controlled_since = before_current_turn; }}\nmana A = {{ red: 1, colorless: 2 }};"
        )
    };
    // Each keyword on its own line is an ability of its own: the activation is third.
    let (code, out) = run(&on_bf(SEPARATE_KEYWORDS), "A activate $c ability printed 3;");
    assert_eq!(code, Code::Legal, "{out}");
    let (code, _) = run(&on_bf(SEPARATE_KEYWORDS), "A activate $c ability printed 2;");
    assert_ne!(code, Code::Legal);
    // "Deathtouch, lifelink" is one line: the mana ability is second.
    let (code, out) = run(&on_bf(JOINED_KEYWORDS), "A activate $c ability printed 2;");
    assert_eq!(code, Code::Legal, "{out}");
}

/// A kicker creature (stand-in "kicker regenerator") with a `{B}` ability.
const KICKER: &str = "712d7eb4-4044-4852-a5da-57635d3086b0";
/// An enchantment with cumulative upkeep, then a `{1}{U}` ability.
const UPKEEP: &str = "f2cedb38-12b0-4489-a62b-9b6a3776d695";
/// A creature with trample, prowess, then an activated ability.
const PROWESS: &str = "f08d8fc5-c7fb-4913-92fc-06a0d4311d71";

#[test]
fn a_keyword_and_its_own_row_print_one_line() {
    if !have_release() {
        return;
    }
    let on_bf = |id: &str| {
        format!(
            "card oracle \"{id}\" as $c {{ owner = A; controller = A; zone = battlefield; \
             controlled_since = before_current_turn; }}\nmana A = {{ black: 2, blue: 2, red: 2, colorless: 2 }};"
        )
    };
    // Kicker's casting option, cumulative upkeep's and prowess's trigger print
    // with their keyword on one line (CR 702.33a, 702.24a, 702.108a): the
    // ability after it is line 2 (line 3 after trample's own).
    for (id, n) in [(KICKER, 2), (UPKEEP, 2), (PROWESS, 3)] {
        let (code, out) = run(&on_bf(id), &format!("A activate $c ability printed {n};"));
        assert_ne!(code, Code::Unsupported, "{id}: {out}");
    }
}

#[test]
fn non_hold_cast_after_blocks_runs_combat_to_its_end() {
    if !have_release() {
        return;
    }
    // The trick resolves before damage; the combat then runs to its end, so
    // one explicit pass pair leaves main2 for the end step instead of
    // stepping from declare blockers to combat damage.
    let state = format!(
        "mana A = {{ red: 1 }};\ncard oracle \"{JAB}\" as $trick {{ owner = A; zone = A.hand; }}\n{}\n{}",
        bear("mine", "A"),
        bear("theirs", "B")
    );
    let (code, out) = run(
        &state,
        "A attack [$mine] at B hold;\nB block [$theirs -> $mine];\n\
         A cast $trick targeting $theirs;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$theirs.zone = B.graveyard",
            "$mine.zone = battlefield",
            "combat.present = false",
            "turn.phase = ending",
        ],
    );
}

/// A Class with a level 2 and a level 3 bar.
const CLASS: &str = "36f68aa3-9955-46f1-bc87-497f16ef5222";

#[test]
fn class_level_bars_are_printed_lines() {
    if !have_release() {
        return;
    }
    let state = format!(
        "card oracle \"{CLASS}\" as $c {{ owner = A; controller = A; zone = battlefield; }}\n\
         mana A = {{ blue: 10 }};"
    );
    // Lines: the level 1 ability, the level 2 bar, its trigger, the level 3 bar.
    let (code, out) = run(&state, "A activate $c ability printed 2;");
    assert_eq!(code, Code::Legal, "{out}");
    assert_eq!(run(&state, "A activate $c ability printed 4 hold;").0, Code::Illegal);
}

/// A one-mana blue instant: target creature gets -3/-0 until end of turn, amass 1.
const AMASS_SHRINK: &str = "a9720545-37f4-42f1-932f-13ef88c9ea72";
/// A three-mana blue instant: counter target spell, amass 1.
const AMASS_COUNTER: &str = "1b415806-a3e3-4d87-b4c1-ccd11a8ee589";
/// A 1/1 changeling creature (counts as an Army on the battlefield).
const CHANGELING: &str = "d50b1d2e-1825-432a-ab73-068fdc356f50";
/// A two-mana black creature: when it enters, each opponent discards a card.
const ENTRY_DISCARD: &str = "2f807301-37df-4724-871a-08e3512b07b3";
/// A land whose printed ability 1 draws two cards, then discards three cards.
const DRAW_DISCARD_LAND: &str = "54022a10-c9f0-458d-a0ed-228843cd9a40";

#[test]
fn singleton_amass_army_choose_is_accepted_at_priority() {
    if !have_release() {
        return;
    }
    // Active player amasses a fresh Army token, then names it in a choose action.
    let state = format!(
        "mana A = {{ blue: 1 }};\n\
         card oracle \"{AMASS_SHRINK}\" as $spell {{ owner = A; zone = hand; }}\n{}",
        bear("foe", "B")
    );
    for pick in ["$created_token_1", "[$created_token_1]"] {
        let (code, out) = run(
            &state,
            &format!("A cast $spell targeting $foe;\nA choose for $spell choice 0 = {pick};"),
        );
        assert_eq!(code, Code::Legal, "{pick}\n{out}");
        has(&out, &["$created_token_1.counter[\"+1/+1\"] = 1"]);
    }

    // Non-active player casts a counter-and-amass instant on A's turn; priority returns to A.
    let counter_state = format!(
        "mana A = {{ red: 1 }};\nmana B = {{ colorless: 1, blue: 2 }};\n\
         card oracle \"{JAB}\" as $jab {{ owner = A; zone = hand; }}\n\
         card oracle \"{AMASS_COUNTER}\" as $counter {{ owner = B; zone = hand; }}"
    );
    let (code, out) = run(
        &counter_state,
        "A cast $jab targeting B hold;\nA pass priority;\n\
         B cast $counter targeting $jab;\nB choose for $counter choice 0 = $created_token_1;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$created_token_1.counter[\"+1/+1\"] = 1"]);

    // Existing sole Army creature grows without creating a token; naming it is accepted.
    let existing = format!(
        "{state}\ncard oracle \"{CHANGELING}\" as $army {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let (code, out) = run(
        &existing,
        "A cast $spell targeting $foe;\nA choose for $spell choice 0 = $army;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$army.counter[\"+1/+1\"] = 1"]);

    // Duplicate choose at priority is still illegal.
    let (code, out) = run(
        &existing,
        "A cast $spell targeting $foe;\n\
         A choose for $spell choice 0 = $army;\nA choose for $spell choice 0 = $army;",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

#[test]
fn forced_and_empty_hand_discard_choose_accepted_at_priority() {
    if !have_release() {
        return;
    }
    // Opponent with an empty hand supplies `[]` after an entry discard resolves.
    let empty = format!(
        "mana A = {{ colorless: 1, black: 1 }};\n\
         card oracle \"{ENTRY_DISCARD}\" as $rat {{ owner = A; zone = hand; }}"
    );
    let (code, out) = run(&empty, "A cast $rat;\nB choose for $rat choice 0 = [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$rat.zone = battlefield", "B.hand.objects = []"]);

    // Active player draws 2 then forced-discards all 3 cards at priority.
    let land = format!(
        "card oracle \"{DRAW_DISCARD_LAND}\" as $site {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $h1 {{ owner = A; zone = hand; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{BEAR}\" as $d1; card oracle \"{BEAR}\" as $d2; }}"
    );
    let (code, out) = run(
        &land,
        "A activate $site ability printed 1;\nA choose for $site choice 0 = [$h1, $d1, $d2];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$h1.zone = A.graveyard", "$d1.zone = A.graveyard", "$d2.zone = A.graveyard"]);

    // Wrong subset of forced-discarded cards is rejected.
    let (code, out) = run(
        &land,
        "A activate $site ability printed 1;\nA choose for $site choice 0 = [$h1, $d1];",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}
