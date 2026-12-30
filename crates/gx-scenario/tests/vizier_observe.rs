//! Observation tests for the compliance-corpus adapter: combat stages and
//! mana pool units (docs/compliance.md#observations).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A one-mana red instant that deals damage (the 614 doubler scenario's).
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// A vanilla 2/2 green creature (the 608 scenario's).
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// An equipment that creates a 1/1 token on entry (the 701 scenario's).
const RIG: &str = "28b22709-3e69-4eb7-8a3d-b75b6e65f30e";
/// A sorcery that searches its controller's library and shuffles (the 701.23d scenario's).
const TUTOR: &str = "14589b6b-1814-46f9-a364-83cc15dacac2";
/// An instant that shuffles creature cards from target player's graveyard into their library (the 701.24d scenario's).
const SHUFFLE_TARGET: &str = "3a225d39-c1f8-4ab0-98ec-dad63bf268db";
/// A sorcery that puts the top cards of a library back in any order, then may shuffle it.
const REORDER: &str = "57f90b30-bcb0-447e-8788-5c5ded187207";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_observe: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.obs\";\ncase = \"obs\";\nrules = \"r\";\noracle = \"o\";\n\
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
fn combat_stage_tracks_each_combat_step_and_omits_outside_combat() {
    if !have_release() {
        return;
    }
    // Outside combat: combat.stage is absent.
    let (code, out) = run(&bear("a", "A"), "A pass priority;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(
        !out.contains("combat.stage"),
        "combat.stage must be omitted outside combat:\n{out}"
    );

    // Held after declaring attackers: attackers_declared.
    let (code, out) = run(&bear("a", "A"), "A attack [$a] at B hold;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_attackers",
            "combat.stage = attackers_declared",
        ],
    );

    // Passed into declare_blockers with no blockers declared yet: attackers_declared.
    let (code, out) = run(
        &bear("a", "A"),
        "A attack [$a] at B hold;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_blockers",
            "combat.stage = attackers_declared",
        ],
    );

    // Passed into declare_blockers waiting on B's blocker choice: attackers_declared.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_blockers",
            "combat.stage = attackers_declared",
        ],
    );

    // Held after declaring blockers: blockers_declared.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nB block [$b -> $a] hold;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "turn.step = declare_blockers",
            "combat.stage = blockers_declared",
        ],
    );

    // Passed from blockers_declared into combat_damage: damage.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nB block [$b -> $a] hold;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["turn.step = combat_damage", "combat.stage = damage"],
    );

    // Passed from combat_damage into end_of_combat: complete.
    let (code, out) = run(
        &format!("{}\n{}", bear("a", "A"), bear("b", "B")),
        "A attack [$a] at B hold;\nB block [$b -> $a] hold;\nA pass priority;\nB pass priority;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["turn.step = end_of_combat", "combat.stage = complete"],
    );

    // Unheld attack settles past end_of_combat into postcombat_main: stage omitted.
    let (code, out) = run(&bear("a", "A"), "A attack [$a] at B;");
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["turn.phase = postcombat_main", "combat.present = false"],
    );
    assert!(
        !out.contains("combat.stage"),
        "combat.stage must be omitted after combat ends:\n{out}"
    );
}

#[test]
fn mana_pool_observation_emits_remaining_unrestricted_units() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        "mana A = { white: 1, red: 2, colorless: 3 };",
        &format!("A cast oracle \"{JAB}\" as $j targeting B;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "B.life = 18",
            "A.mana[0].kind = white",
            "A.mana[0].amount = 1",
            "A.mana[0].snow = false",
            "A.mana[0].restrictions = []",
            "A.mana[0].riders = []",
            "A.mana[0].expires = never",
            "A.mana[1].kind = red",
            "A.mana[1].amount = 1",
            "A.mana[2].kind = colorless",
            "A.mana[2].amount = 3",
        ],
    );
    assert!(
        !out.contains("A.mana[3]"),
        "unexpected 4th mana cell:\n{out}"
    );
    assert!(!out.contains("B.mana[0]"), "B pool is empty:\n{out}");
}

#[test]
fn library_identity_epoch_tracks_per_seat_shuffles() {
    if !have_release() {
        return;
    }
    // Searching an empty library still shuffles that seat's library once (CR 701.24a, 701.24e),
    // while shuffling target opponent's library bumps only the opponent's epoch.
    let (code, out) = run(
        "mana A = { black: 2, green: 2, colorless: 6 };",
        &format!(
            "A cast oracle \"{TUTOR}\" as $t;\n\
             A cast oracle \"{SHUFFLE_TARGET}\" as $s1 targeting B;\n\
             A cast oracle \"{SHUFFLE_TARGET}\" as $s2 targeting B;\n\
             checkpoint;\n\
             assert_replay;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "A.library.identity_epoch = 1",
            "B.library.identity_epoch = 2",
            "battlefield.identity_epoch = 0",
            "stack.identity_epoch = 0",
        ],
    );
}

/// An officer whose activation looks at the top cards and may take one to hand.
const INSPECT: &str = "97dfc025-afc2-42d8-a20a-f29d60754a2e";
/// A card the officer may take.
const ELIGIBLE: &str = "a322ad80-e64b-4e9a-b542-3a036dc14d28";

#[test]
fn putting_looked_at_cards_back_in_random_order_is_not_a_shuffle() {
    if !have_release() {
        return;
    }
    // CR 401.4: declining the pick puts every seen card on the bottom in a random
    // order, which leaves the library's identity epoch at 0.
    let state = format!(
        "mana A = {{ white: 1, colorless: 3 }};\n\
         card oracle \"{INSPECT}\" as $o {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = before_current_turn; }}\n\
         zone A.library bottom_to_top {{ card oracle \"{ELIGIBLE}\" as $e; }}"
    );
    let (code, out) = run(
        &state,
        "A activate $o ability printed 1;\nA choose for $o choice 0 = [];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.library.identity_epoch = 0"]);
}

#[test]
fn the_only_card_of_a_library_put_back_in_any_order_is_ordered() {
    if !have_release() {
        return;
    }
    // CR 608.2c, 701.24a: the one possible order is applied, then the library is shuffled.
    let state = format!(
        "mana A = {{ green: 1 }};\n\
         zone B.library bottom_to_top {{ card oracle \"{BEAR}\" as $e; }}"
    );
    let cast = format!("A cast oracle \"{REORDER}\" as $s targeting B;\ncheckpoint;\nA choose for $s choice 0 = $s;");
    let (code, out) = run(&state, &cast);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.library.identity_epoch = 2"]);
}

#[test]
fn match_end_reason_reports_concession_life_total_and_empty_library() {
    // Concession (CR 104.3a): needs no card data.
    let (code, out) = run(
        "player A { life = 21; }\nplayer B { life = 19; }",
        "B concede;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "result.ended = true",
            "result.reason = concession",
            "result.A = win",
            "result.B = loss",
            "A.participation = playing",
            "B.participation = conceded",
        ],
    );

    // Empty-library draw loss (CR 704.5b): turn 2 upkeep -> draw step with empty library.
    let (code, out) = run(
        "turn { number = 2; active = A; phase = beginning; step = upkeep; upcoming = [B, A]; }\n\
         priority { holder = A; started_with = A; passed = []; }",
        "A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "result.ended = true",
            "result.reason = empty_library",
            "result.A = loss",
            "result.B = win",
            "A.participation = lost",
            "B.participation = playing",
        ],
    );

    if !have_release() {
        return;
    }
    // Life-total loss (CR 704.5a): lethal burn drops B to 0 life.
    let (code, out) = run(
        "player B { life = 2; }\nmana A = { red: 1 };",
        &format!("A cast oracle \"{JAB}\" as $j targeting B;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "result.ended = true",
            "result.reason = life_total",
            "result.A = win",
            "result.B = loss",
            "B.life = 0",
            "B.participation = lost",
        ],
    );
}

/// A loss the suite's end reasons have no word of their own for is `rule`
/// (CR 104.3d, 704.6c).
#[test]
fn match_end_reason_reports_poison_and_commander_damage_as_rule() {
    if !have_release() {
        return;
    }
    let lost = ["result.ended = true", "result.reason = rule", "result.A = win", "result.B = loss"];
    // A target player draws three cards, loses 3 life and gets three poison counters.
    let mut state = String::from("mana A = { black: 6, colorless: 9 };\n");
    for i in 0..9 {
        state += &format!("card oracle \"{ELIGIBLE}\" as $d{i} {{ owner = B; zone = library; }}\n");
    }
    let poison = |n: u32| format!("player B {{ life = 20; counters = {{\"poison\": {n}}}; }}\n{state}");
    let cast = "A cast oracle \"8253fcac-0c07-41e8-afa4-34021f9ef6f4\" as $s targeting B;";
    let (code, out) = run(&poison(7), cast);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &lost);
    has(&out, &["B.life = 17", "B.participation = lost"]);
    let (code, out) = run(&poison(6), cast);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["result.ended = false"]);

    let leader = |n: u32| {
        format!(
            "player B {{ life = 40; }}\ncard oracle \"ed66cd31-958f-4b28-82a3-e04acc819afc\" as $leader \
             {{ owner = A; controller = A; zone = battlefield; controlled_since = before_current_turn; \
             commander = A; counters = {{ \"+1/+1\": {n} }}; }}"
        )
    };
    let (code, out) = run(&leader(12), "A attack [$leader] at B hold; B block [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &lost);
    has(&out, &["B.life = 19", "B.participation = lost"]);
    let (code, out) = run(&leader(11), "A attack [$leader] at B hold; B block [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["result.ended = false", "B.life = 20"]);
}

#[test]
fn created_tokens_are_numbered_in_object_arena_order() {
    if !have_release() {
        return;
    }
    // Two token-creating permanents enter under A then B (on B's main phase);
    // the first token occupies the lower arena slot and must be $created_token_1.
    let (code, out) = run(
        &format!(
            "turn {{ number = 1; active = A; phase = postcombat_main; step = none; upcoming = [B, A]; }}\n\
             priority {{ holder = A; started_with = A; passed = []; }}\n\
             card oracle \"{BEAR}\" as $b_lib {{ owner = B; zone = B.library; }}"
        ),
        &format!(
            "A cast oracle \"{RIG}\" as $r1;\n\
             A pass priority;\n\
             B pass priority;\n\
             A pass priority;\n\
             B pass priority;\n\
             B pass priority;\n\
             A pass priority;\n\
             B pass priority;\n\
             A pass priority;\n\
             B cast oracle \"{RIG}\" as $r2;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$created_token_1.controller = A",
            "$created_token_2.controller = B",
        ],
    );
    assert!(
        out.contains("$created_token_1.definition = \"portable:token:"),
        "token definition missing:\n{out}"
    );
}

#[test]
fn ceased_tokens_leave_no_gap_in_the_final_numbering() {
    if !have_release() {
        return;
    }
    // The first token dies to a spell addressed by its action handle; the
    // second survives and is the only token, so it is $created_token_1.
    let (code, out) = run(
        &format!(
            "turn {{ number = 1; active = A; phase = postcombat_main; step = none; upcoming = [B, A]; }}\n\
             priority {{ holder = A; started_with = A; passed = []; }}\n\
             card oracle \"{BEAR}\" as $b_lib {{ owner = B; zone = B.library; }}"
        ),
        &format!(
            "A cast oracle \"{RIG}\" as $r1;\n\
             A pass priority;\n\
             B pass priority;\n\
             A pass priority;\n\
             B pass priority;\n\
             B cast oracle \"{JAB}\" as $j targeting $created_token_1;\n\
             B pass priority;\n\
             A pass priority;\n\
             B pass priority;\n\
             A pass priority;\n\
             B cast oracle \"{RIG}\" as $r2;\n\
             B pass priority;\n\
             A pass priority;\n\
             B pass priority;\n\
             A pass priority;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$created_token_1.controller = B"]);
    assert!(!out.contains("created_token_2"), "{out}");
}

#[test]
fn observation_covers_pt_counters_phasing_deck_flags_departure_and_shuffles() {
    let (code, out) = run(
        "player C { life = 20; }\n\
         turn { number = 2; active = A; phase = precombat_main; step = none; }\n\
         priority { holder = A; started_with = A; passed = []; }",
        "A concede;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(!out.contains("turn.active_player"), "{out}");
    has(&out, &["priority.holder = B", "priority.started_with = B"]);
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!(
            "mana A = {{ green: 2, colorless: 4 }};\n\
             card oracle \"{BEAR}\" as $a {{ owner = A; controller = A; zone = battlefield; \
               counters = {{\"+0/+1\": 2, \"+1/+2\": 1, \"-0/-1\": 1, \"charge\": 3}}; }}\n\
             card oracle \"{BEAR}\" as $p {{ owner = A; controller = A; zone = battlefield; phased_out = true; }}\n\
             zone A.library bottom_to_top {{ card oracle \"{BEAR}\" as $a1; card oracle \"{BEAR}\" as $a2; }}\n\
             card oracle \"{BEAR}\" as $b1 {{ owner = B; zone = B.library; }}"
        ),
        &format!("A cast oracle \"{SHUFFLE_TARGET}\" as $t targeting A;"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$a.power = 3",
            "$a.toughness = 5",
            "$a.counter[\"charge\"] = 3",
            "$a.face = \"front\"",
            "$a.face_down = false",
            "$a.orientation = \"normal\"",
            "$a.can_be_commander = false",
            "$a.unlimited_copies = false",
            "$a.phased_out = false",
            "$p.phased_out = true",
            "$a1.zone = A.library",
            "$a2.zone = A.library",
            "$b1.zone = B.library",
            "A.library.identity_epoch = 1",
            "priority.started_with = A",
        ],
    );
}

#[test]
fn upcoming_players_lists_only_queued_extra_turns() {
    if !have_release() {
        return;
    }
    let (code, out) = run(&bear("b", "A"), "A pass priority;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["turn.upcoming_players = []"]);
}

/// An extra-turn sorcery (CR 500.7): taken before the declared turns.
const EXTRA_TURN: &str = "89aa65d9-2502-40b0-90b6-b25a8e9f6155";

#[test]
fn a_queued_extra_turn_is_listed_before_the_turns_the_fixture_declared() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!(
            "turn {{ number = 2; active = A; phase = precombat_main; step = none; upcoming = [B, A]; }}\n\
             mana A = {{ blue: 2, colorless: 3 }}\n\
             card oracle \"{EXTRA_TURN}\" as $x {{ owner = A; zone = A.hand; }}"
        ),
        "A cast $x;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["turn.upcoming_players = [A, B, A]"]);
}

/// CR 205.3m: the list holds the newest creature types, and writes a plain apostrophe.
#[test]
fn creature_types_are_the_engines_own_list() {
    let all = gx_scenario::vizier::creature_types();
    for n in ["C'tan", "Shi'ar", "Klingon", "Time Lord", "Zombie"] {
        assert!(all.iter().any(|t| t == n), "{n}");
    }
    assert!(all.windows(2).all(|w| w[0] < w[1]));
}

/// CR 104.2b: who wins by an effect wins, and the others lose. CR 106.6: mana with a restriction is read with it.
/// CR 401.2: cards named one by one lie on those of a library's block.
#[test]
fn a_win_a_restriction_and_a_library_are_read_as_they_are() {
    if !have_release() {
        return;
    }
    let at = |id: &str, alias: &str, zone: &str| {
        format!("card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = {zone}; }}\n")
    };
    let end = "turn { number = 2; active = B; phase = ending; step = end; upcoming = [A, B]; }\nplayer A { life = 40; }\n";
    let win = end.to_string() + &at("5ae3cbb9-9f0c-4077-ae7c-fba660d7fb4b", "f", "battlefield");
    let passes = "B pass priority;\nA pass priority;\nA pass priority;\nB pass priority;";
    let (code, out) = run(&win, passes);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["result.ended = true", "result.A = win", "result.B = loss"]);
    let (code, out) = run(&at("215fd0b4-5817-4335-a0ed-1694e44bde41", "h", "battlefield"), "A activate $h ability printed 1;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.mana[1].kind = blue", "A.mana[1].source = $h"]);
    assert!(!out.contains("A.mana[1].restrictions = []"), "{out}");
    let forest = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
    let library = at(forest, "a", "library") + &at(forest, "b", "library")
        + &format!("zone A.library bottom_to_top {{ card oracle \"{forest}\" as $x; card oracle \"{forest}\" as $y; }}\n");
    let (code, out) = run(&library, "A pass priority;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.library.objects = [$x, $y, $a, $b]"]);
}

/// CR 103.6: with `priority { available = false; }` the opening hands are held, and a card may act from one before
/// the first turn.
#[test]
fn a_card_acts_from_an_opening_hand() {
    if !have_release() {
        return;
    }
    let forest = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
    let library = |seat: &str| {
        let cards: Vec<String> = (0..6)
            .map(|i| format!("card oracle \"{forest}\" as ${}{i};", seat.to_lowercase()))
            .collect();
        format!("zone {seat}.library bottom_to_top {{ {} }}\n", cards.join(" "))
    };
    let state = "turn { number = 1; active = A; phase = beginning; step = untap; upcoming = [B, A]; }\n\
                 priority { available = false; }\n\
                 card oracle \"89215e6d-ebe7-4eb0-9999-11ee2e6eb1d2\" as $d { owner = A; zone = hand; }\n"
        .to_string()
        + &library("A")
        + &library("B");
    let acts = "A keep opening_hand;\nB keep opening_hand;\nA choose for $d choice 0 = ordered [$d];\n\
                A pass priority;\nB pass priority;\nA choose for $d choice 0 = [$a2];";
    let (code, out) = run(&state, acts);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$a2.zone = A.library", "$a3.zone = exile", "$a5.zone = exile"]);
}
