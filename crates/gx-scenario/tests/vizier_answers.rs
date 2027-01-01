//! The compliance adapter's answers the engine takes in another shape
//! (docs/compliance.md): a named opponent at a question asked once for each
//! of them (CR 702.116a), a chapter counted from 1 (CR 702.155), an empty
//! list at an optional target stage (CR 115.6, 603.3d), a lone legal
//! announcement (CR 107.3b), and a regeneration shield named by number
//! (CR 701.19a, 616.1). Each legal case runs again with a save and restore
//! and a replay in the middle and at its end. Needs the pinned release
//! (`.cards/oracle-grammar`): without it each test prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A creature with myriad.
const MYRIAD: &str = "18ae6be7-cfb6-42e3-a04e-99e9c1471ecd";
/// A planeswalker.
const WALKER: &str = "fe0fcb4e-92fd-4e64-99d1-043092ea21e3";
/// A Saga with read ahead and three chapters, cost one green and two generic.
const SAGA: &str = "7d723a6f-854f-43df-9401-a4eb0c0f639f";
/// A creature that gives each opponent's creature "up to one" haste and
/// annihilator, one target for each opponent.
const BORROWER: &str = "8f48c43e-fa70-4c4f-bb88-be0526303453";
/// A tapped creature that can be borrowed.
const VICTIM: &str = "18fe834f-4417-4df8-a49c-98e9bf2f87d2";
/// A creature that regenerates for `{B}`.
const REGENERATOR: &str = "1eb6c28d-ebac-4016-ad07-c90081ee4983";
/// A destroy spell with one target.
const DESTROY: &str = "938b4e2c-88d9-4637-bc00-e228920c9a78";
/// An instant that regenerates its target, cost one white.
const WARD: &str = "0544b707-ec67-43e3-a25d-fd7005ab673d";
/// A card that discovers, cast with generic and red mana.
const DISCOVER: &str = "a0a1cd2b-ed7c-4cce-8497-4873e1e5e3df";
/// The library under it, bottom to top: a skipped card, the one found (a
/// spell whose cost has X), a card of a larger value and a land.
const LIB_0: &str = "19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8";
const LIB_1: &str = "7a51780a-fa28-4ee0-94c7-4330800ca9cb";
const LIB_2: &str = "028fa430-722d-45aa-b415-3f84076091a9";
const LIB_3: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_answers: no .cards/oracle-grammar; skipped");
    false
}

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.a\";\ncase = \"a\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

/// Runs a case, and again with `checkpoint;` after every action and
/// `assert_replay;` at its end: a legal case must observe the same either way.
fn run(state: &str, actions: &str) -> (Code, String) {
    let (code, out) = run_once(state, actions);
    if code == Code::Legal {
        let saved: String = actions
            .lines()
            .flat_map(|l| [l, "checkpoint;"])
            .chain(["assert_replay;"])
            .collect::<Vec<_>>()
            .join("\n");
        let (again_code, again) = run_once(state, &saved);
        assert_eq!(again_code, code, "{again}");
        assert_eq!(
            facts(&again),
            facts(&out),
            "a save and restore changed the case"
        );
    }
    (code, out)
}

/// The observation without its per-action result lines.
fn facts(out: &str) -> Vec<&str> {
    out.lines().filter(|l| !l.starts_with("action[")).collect()
}

fn has(out: &str, facts: &[&str]) {
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn myriad(answers: &str) -> (Code, String) {
    myriad_beside("", answers)
}

/// The myriad board with the cards of `more` on it too.
fn myriad_beside(more: &str, answers: &str) -> (Code, String) {
    run(
        &format!(
            "{more}player D {{ life = 20; }}\nplayer C {{ life = 20; }}\n\
             turn {{ number = 2; active = A; phase = precombat_main; step = none; \
             upcoming = [B, C, D, A]; }}\n\
             priority {{ holder = A; started_with = A; passed = []; }}\n\
             card oracle \"{MYRIAD}\" as $subject {{ owner = A; controller = A; \
             zone = battlefield; controlled_since = before_current_turn; }}"
        ),
        &format!("A attack [$subject] at B;\n{answers}\nB block [];"),
    )
}

#[test]
fn myriad_names_the_opponent_it_says_yes_to_and_an_empty_list_says_no() {
    if !have_release() {
        return;
    }
    let (code, yes_d) = myriad(
        "A choose for $subject choice 0 = [];\nA choose for $subject choice 1 = D;",
    );
    assert_eq!(code, Code::Legal, "{yes_d}");
    let (code, yes_c) = myriad(
        "A choose for $subject choice 0 = C;\nA choose for $subject choice 1 = [];",
    );
    assert_eq!(code, Code::Legal, "{yes_c}");
    assert_ne!(facts(&yes_c), facts(&yes_d), "the opponent named was ignored");
    // No for both opponents: no copy at all.
    let (code, none) = myriad("A choose for $subject choice 0 = [];\nA choose for $subject choice 1 = [];");
    assert_eq!(code, Code::Legal, "{none}");
    assert_ne!(facts(&none), facts(&yes_d));
}

#[test]
fn myriad_two_copies_leave_no_trigger_waiting_at_the_end_of_combat() {
    if !have_release() {
        return;
    }
    // Both yes: the two exile triggers wait together at the end of combat
    // step (CR 603.3b, 702.116a); they are alike, so the order is no one's
    // answer and combat runs on to the second main phase.
    let (code, out) = myriad("A choose for $subject choice 0 = C;\nA choose for $subject choice 1 = D;");
    assert_eq!(code, Code::Legal, "{out}");
    // Each copy hit its own player, the original B, and no copy is left.
    has(&out, &["B.life = 17", "C.life = 17", "D.life = 17"]);
}

/// The copy attacks "that player or a planeswalker they control" (CR 702.116a):
/// the case names the planeswalker where it says yes, the engine asks later.
#[test]
fn myriad_a_planeswalker_named_says_yes_and_is_attacked() {
    if !have_release() {
        return;
    }
    let walker = |of: &str| {
        format!(
            "card oracle \"{WALKER}\" as $w {{ counters = {{\"loyalty\": 5}}; owner = {of}; \
             controller = {of}; zone = battlefield; }}\n"
        )
    };
    let c = "A choose for $subject choice 0 = C;\n";
    let to = |d: &str| format!("{c}A choose for $subject choice 1 = {d};");
    let (code, out) = myriad_beside(&walker("D"), &to("$w"));
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["B.life = 17", "C.life = 17", "D.life = 20", "$w.counter[\"loyalty\"] = 2"]);
    // The player named although they control one.
    let (code, out) = myriad_beside(&walker("D"), &to("D"));
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["D.life = 17", "$w.counter[\"loyalty\"] = 5"]);
    // The first copy's defender is asked after the no to the second.
    let first = "A choose for $subject choice 0 = $w;\nA choose for $subject choice 1 = [];";
    let (code, out) = myriad_beside(&walker("C"), first);
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["C.life = 20", "D.life = 20", "$w.counter[\"loyalty\"] = 2"]);
    // The first question is about C, not about the player who controls it.
    for of in ["B", "D"] {
        let (code, out) = myriad_beside(&walker(of), "A choose for $subject choice 0 = $w;");
        stops_there(code, &out);
    }
}

#[test]
fn myriad_another_player_than_the_one_asked_is_illegal() {
    if !have_release() {
        return;
    }
    // The first question is about C; D, the defender B and the controller are
    // each not the player it is about.
    for who in ["D", "B", "A"] {
        let (code, out) = myriad(&format!("A choose for $subject choice 0 = {who};"));
        stops_there(code, &out);
    }
}

fn saga(n: u8) -> (Code, String) {
    run(
        &format!(
            "mana A = {{ green: 1, colorless: 2 }};\n\
             card oracle \"{SAGA}\" as $subject {{ owner = A; zone = hand; }}"
        ),
        &format!(
            "A cast $subject hold;\nA pass priority; B pass priority;\n\
             A choose for $subject choice 0 = {n};"
        ),
    )
}

#[test]
fn read_ahead_counts_chapters_from_one() {
    if !have_release() {
        return;
    }
    let (code, first) = saga(1);
    assert_eq!(code, Code::Legal, "{first}");
    let (code, third) = saga(3);
    assert_eq!(code, Code::Legal, "{third}");
    assert_ne!(facts(&first), facts(&third), "the number was ignored");
    has(&first, &["$subject.counter[\"lore\"] = 1"]);
}

#[test]
fn read_ahead_refuses_past_the_last_chapter_and_is_never_asked_for_zero() {
    if !have_release() {
        return;
    }
    // CR 702.155a: the engine lists no chapter 0, so its refusal would be the adapter's own.
    for (n, want) in [(0, Code::Unsupported), (4, Code::Illegal)] {
        let (code, out) = saga(n);
        assert_eq!(code, want, "{n}: {out}");
    }
}

fn borrow(answers: &str) -> (Code, String) {
    run(
        &format!(
            "player C {{ life = 40; }}\n\
             turn {{ number = 2; active = A; phase = precombat_main; step = none; \
             upcoming = [B, C, A]; }}\n\
             card oracle \"{BORROWER}\" as $subject {{ owner = A; zone = hand; }}\n\
             card oracle \"{VICTIM}\" as $victim_b {{ owner = B; controller = B; \
             zone = battlefield; tapped = true; }}\n\
             card oracle \"{VICTIM}\" as $victim_c {{ owner = C; controller = C; \
             zone = battlefield; tapped = true; }}\n\
             mana A = {{ colorless: 6, red: 1 }};"
        ),
        &format!("A cast $subject;\n{answers}\nA pass priority; B pass priority; C pass priority;"),
    )
}

#[test]
fn an_empty_list_at_an_up_to_target_stage_closes_it() {
    if !have_release() {
        return;
    }
    let (code, out) = borrow("A choose for $subject choice 0 = [];\nA choose for $subject choice 1 = [];");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$victim_b.controller = B", "$victim_c.controller = C"]);
}

#[test]
fn none_for_the_first_opponent_keeps_the_second_position() {
    if !have_release() {
        return;
    }
    let (code, out) = borrow(
        "A choose for $subject choice 0 = [];\nA choose for $subject choice 1 = $victim_c;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$victim_c.controller = A", "$victim_b.controller = B"]);
}

#[test]
fn a_free_cast_with_x_gets_its_one_legal_value_unasked() {
    if !have_release() {
        return;
    }
    let (code, out) = run(
        &format!(
            "card oracle \"{DISCOVER}\" as $subject {{ owner = A; controller = A; zone = hand; }}\n\
             mana A = {{ colorless: 2, red: 2 }};\n\
             zone A.library bottom_to_top {{\n\
             card oracle \"{LIB_0}\" as $untouched; card oracle \"{LIB_1}\" as $hit;\n\
             card oracle \"{LIB_2}\" as $expensive; card oracle \"{LIB_3}\" as $land;\n}}"
        ),
        "A cast $subject hold;\nA pass priority;\nB pass priority;\nA pass priority;\nB pass priority;\n\
         A choose for $subject choice 0 = $hit;\nA pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
}

/// The action before the last is refused: no answer to the case, and not `illegal`,
/// which a case may expect of its last action.
#[track_caller]
fn stops_there(code: Code, out: &str) {
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("drive:stopped-early") && out.contains("is illegal here"), "{out}");
}

fn regen(first: &str, second: &str) -> (Code, String) {
    run(
        &format!(
            "card oracle \"{DESTROY}\" as $first_card {{ owner = A; zone = hand; }}\n\
             card oracle \"{DESTROY}\" as $second_card {{ owner = A; zone = hand; }}\n\
             card oracle \"{REGENERATOR}\" as $creature {{ owner = A; controller = A; zone = battlefield; }}\n\
             mana A = {{ black: 11 }};"
        ),
        &format!(
            "A activate $creature ability printed 1;\nA activate $creature ability printed 1;\n\
             A cast $first_card as $first targeting $creature;\n{first}\n\
             A cast $second_card as $second targeting $creature;\n{second}"
        ),
    )
}

#[test]
fn a_shield_number_is_taken_once_when_one_of_two_equal_shields_was_used() {
    if !have_release() {
        return;
    }
    let (code, out) = regen("A choose for $creature choice 0 = 2;", "");
    assert_eq!(code, Code::Legal, "{out}");
    let (code, out) = regen("A choose for $creature choice 0 = 1;", "");
    assert_eq!(code, Code::Legal, "{out}");
    // Once: the number cannot be named again for the same regeneration.
    let (code, out) = regen(
        "A choose for $creature choice 0 = 1;\nA choose for $creature choice 0 = 1;",
        "",
    );
    stops_there(code, &out);
}

#[test]
fn a_shield_number_outside_the_shields_or_with_no_regeneration_is_illegal() {
    if !have_release() {
        return;
    }
    for n in [0, 3] {
        let (code, out) = regen(&format!("A choose for $creature choice 0 = {n};"), "");
        stops_there(code, &out);
    }
    // Another seat does not control the permanent.
    let (code, out) = regen("B choose for $creature choice 0 = 1;", "");
    stops_there(code, &out);
    // No regeneration yet: a number at priority is no answer.
    let (code, out) = run(
        &format!(
            "card oracle \"{REGENERATOR}\" as $creature {{ owner = A; controller = A; zone = battlefield; }}\n\
             mana A = {{ black: 11 }};"
        ),
        "A activate $creature ability printed 1;\nA activate $creature ability printed 1;\n\
         A choose for $creature choice 0 = 1;",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

/// Two shields of the creature's own ability and one of a spell: the engine
/// asks for none of the three (CR 701.19a), so each number names one, once.
#[test]
fn shields_of_different_sources_are_numbered_together() {
    if !have_release() {
        return;
    }
    let go = |answers: &str| {
        run(
            &format!(
                "card oracle \"{DESTROY}\" as $first_card {{ owner = A; zone = hand; }}\n\
                 card oracle \"{WARD}\" as $ward_card {{ owner = A; zone = hand; }}\n\
                 card oracle \"{REGENERATOR}\" as $creature {{ owner = A; controller = A; zone = battlefield; }}\n\
                 mana A = {{ black: 11, white: 1 }};"
            ),
            &format!(
                "A activate $creature ability printed 1;\nA activate $creature ability printed 1;\n\
                 A cast $ward_card as $ward targeting $creature;\n\
                 A cast $first_card as $first targeting $creature;\n{answers}"
            ),
        )
    };
    for n in 1..=3 {
        let (code, out) = go(&format!("A choose for $creature choice 0 = {n};"));
        assert_eq!(code, Code::Legal, "{n}: {out}");
    }
    for again in ["4", "1;\nA choose for $creature choice 0 = 1"] {
        let (code, out) = go(&format!("A choose for $creature choice 0 = {again};"));
        assert_eq!(code, Code::Illegal, "{again}: {out}");
    }
}

/// A creature with "{X}{G}{G}: deals X damage to each creature with flying".
const SWEEPER: &str = "2d0c73da-ed8c-44fc-abd9-7c344b1f890d";
/// A 2-toughness-or-more flier under it, and a ground creature.
const FLIER: &str = "7744bae4-a8b7-44a5-9b4c-0048ad4cc448";

fn sweep(pool: &str, actions: &str) -> (Code, String) {
    run(
        &format!(
            "mana A = {{ {pool} }};\n\
             card oracle \"{SWEEPER}\" as $source {{ owner = A; zone = battlefield; }}\n\
             card oracle \"{FLIER}\" as $flyer {{ owner = A; zone = battlefield; }}\n\
             card oracle \"{BEAR}\" as $ground {{ owner = B; zone = battlefield; }}"
        ),
        actions,
    )
}

/// A bear: a ground creature, to show the sweep spares what does not fly.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

#[test]
fn an_activation_with_x_announces_it_before_the_hybrid_pass_and_pays_it() {
    if !have_release() {
        return;
    }
    // CR 107.3a, 602.2b: X = 3 is announced, not the first value listed (0).
    let (code, out) = sweep(
        "green: 2, colorless: 3",
        "A activate $source ability printed 2 hold choosing { variable x = 3; };\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    let (code, zero) = sweep(
        "green: 2, colorless: 3",
        "A activate $source ability printed 2 hold choosing { variable x = 0; };\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{zero}");
    assert_ne!(facts(&out), facts(&zero), "the X announced was ignored");
}

#[test]
fn an_activation_with_x_above_what_the_pool_pays_is_illegal() {
    if !have_release() {
        return;
    }
    // CR 602.2b, 107.3a: {X}{G}{G} with five mana pays X = 3 at most.
    let (code, out) = sweep(
        "green: 2, colorless: 3",
        "A activate $source ability printed 2 hold choosing { variable x = 4; };",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}
