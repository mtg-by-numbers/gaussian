//! The compliance adapter's pick-list answers (CR 608.2d, 700.2), split from
//! `vizier.rs` for its file-length cap. Needs the pinned release
//! (`.cards/oracle-grammar`): without it each test prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A vanilla 2/2 green creature (the 608 scenario's).
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// An artifact creature with a graveyard trigger: whenever a Gate you control
/// enters, you may put this card on top of your library (the 113.6b scenario's).
const GATE_HULK: &str = "386c5895-9713-4c28-9ba8-8ca0caa06c13";
/// A Gate land (the 113.6b scenario's).
const GATE: &str = "ad1712d8-809f-410c-8b91-ffe6fb8a69a1";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier: no .cards/oracle-grammar; skipped");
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

/// A sorcery: target player discards two cards (the 701.9a scenario's).
const DISCARD_TWO: &str = "670b5dfb-ffdf-43ed-acc3-855006e352fc";
/// An instant: bounce target creature, untap up to two lands (the 701.26b scenario's).
const UNTAP_TWO: &str = "ac914d98-221e-426c-8a50-342896b15f9e";
/// A basic blue land (the 701.26b scenario's).
const BLUE_LAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
/// A 0/0 creature with graft 2 (the 702.58a scenario's).
const GRAFT_TWO: &str = "cea79fa0-2a76-41f3-846f-4d1a6ff5f629";
/// A one-blue instant that bounces target creature.
const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";

#[test]
fn list_answers_pick_objects_none_or_ordinals() {
    if !have_release() {
        return;
    }
    let hand = format!(
        "mana A = {{ white: 1, black: 1 }};\n\
         card oracle \"{BEAR}\" as $h1 {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $h2 {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BEAR}\" as $h3 {{ owner = A; zone = A.hand; }}"
    );
    let cast_d = format!("A cast oracle \"{DISCARD_TWO}\" as $d targeting A;");

    // CR 608.2d, 701.9b: discard two of three cards in one pick list.
    let (code, out) = run(
        &hand,
        &format!("{cast_d}\nA choose for $d choice 0 = [$h1, $h2];"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$h1.zone = A.graveyard",
            "$h2.zone = A.graveyard",
            "$h3.zone = A.hand",
        ],
    );

    // One-based ordinals name positions in the offered list.
    let (code, out) = run(
        &hand,
        &format!("{cast_d}\nA choose for $d choice 0 = [1, 3];"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$h1.zone = A.graveyard",
            "$h2.zone = A.hand",
            "$h3.zone = A.graveyard",
        ],
    );

    // Wrong counts, duplicates, and out-of-range ordinals are illegal.
    for bad in ["[]", "[$h1]", "[$h1, $h2, $h3]", "[$h1, $h1]", "[1, 4]"] {
        let (code, out) = run(
            &hand,
            &format!("{cast_d}\nA choose for $d choice 0 = {bad};"),
        );
        assert_eq!(code, Code::Illegal, "{bad}: {out}");
    }

    // CR 608.2d, 700.2: CHOOSE_OBJS ("untap up to two lands") accepts none, one, or ordinals.
    let lands = format!(
        "mana A = {{ colorless: 1, blue: 1 }};\n\
         card oracle \"{BLUE_LAND}\" as $l1 {{ owner = A; controller = A; zone = battlefield; tapped = true; }}\n\
         card oracle \"{BLUE_LAND}\" as $l2 {{ owner = A; controller = A; zone = battlefield; tapped = true; }}\n\
         card oracle \"{BLUE_LAND}\" as $l3 {{ owner = A; controller = A; zone = battlefield; tapped = true; }}\n{}",
        bear("b", "B")
    );
    let cast_u = format!("A cast oracle \"{UNTAP_TWO}\" as $u targeting $b;");

    let (code, out) = run(&lands, &format!("{cast_u}\nA choose for $u choice 0 = [];"));
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$b.zone = B.hand",
            "$l1.tapped = true",
            "$l2.tapped = true",
            "$l3.tapped = true",
        ],
    );

    let (code, out) = run(
        &lands,
        &format!("{cast_u}\nA choose for $u choice 0 = [$l2];"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$l1.tapped = true",
            "$l2.tapped = false",
            "$l3.tapped = true",
        ],
    );

    let (code, out) = run(
        &lands,
        &format!("{cast_u}\nA choose for $u choice 0 = [1, 3];"),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$l1.tapped = false",
            "$l2.tapped = true",
            "$l3.tapped = false",
        ],
    );

    // An empty list declines a yes/no choice; non-empty lists and ordinals are refused.
    let yes_no = format!(
        "card oracle \"{GATE_HULK}\" as $yard {{ owner = A; zone = A.graveyard; }}\n\
         card oracle \"{GATE}\" as $gate {{ owner = A; zone = A.hand; }}"
    );
    let trig = "A play $gate;\nA pass priority;\nB pass priority;";
    let (code, out) = run(
        &yes_no,
        &format!("{trig}\nA choose for $yard choice 0 = [];"),
    );
    assert_eq!(code, Code::Legal, "yes/no []: {out}");
    has(&out, &["$yard.zone = A.graveyard"]);
    for bad in ["[$yard, $gate]", "[1]"] {
        let (code, out) = run(
            &yes_no,
            &format!("{trig}\nA choose for $yard choice 0 = {bad};"),
        );
        assert_eq!(code, Code::Illegal, "yes/no {bad}: {out}");
    }
}

#[test]
fn untap_up_to_skips_choice_when_zero_tapped_lands() {
    if !have_release() {
        return;
    }
    // CR 608.2d, 701.26b: untap up to two lands poses no choice when zero tapped lands exist.
    let untapped_lands = format!(
        "mana A = {{ colorless: 1, blue: 1 }};\n\
         card oracle \"{BLUE_LAND}\" as $l1 {{ owner = A; controller = A; zone = battlefield; tapped = false; }}\n\
         card oracle \"{BLUE_LAND}\" as $l2 {{ owner = A; controller = A; zone = battlefield; tapped = false; }}\n{}",
        bear("b", "B")
    );
    let (code, out) = run(
        &untapped_lands,
        &format!("A cast oracle \"{UNTAP_TWO}\" as $u targeting $b;"),
    );
    assert_eq!(code, Code::Legal, "untap zero tapped lands: {out}");
    has(
        &out,
        &[
            "stack.objects = []",
            "$b.zone = B.hand",
            "$l1.tapped = false",
            "$l2.tapped = false",
        ],
    );
}

fn graft_bounce_state() -> String {
    format!(
        "mana A = {{ green: 2 }};\n\
         mana B = {{ blue: 1 }};\n\
         card oracle \"{GRAFT_TWO}\" as $donor {{ owner = A; controller = A; zone = battlefield; counters = {{\"+1/+1\": 2}}; }}\n\
         card oracle \"{BEAR}\" as $recv {{ owner = A; zone = A.hand; }}\n\
         card oracle \"{BOUNCE}\" as $uns {{ owner = B; zone = B.hand; }}"
    )
}

#[test]
fn graft_skips_may_choice_when_donor_or_receiver_leaves() {
    if !have_release() {
        return;
    }
    let state = graft_bounce_state();
    // CR 122.5, 608.2d, 702.58a: Graft poses no may choice when the donor left the battlefield.
    let (code, out) = run(
        &state,
        "A cast $recv hold;\nA pass priority;\nB pass priority;\nA pass priority;\nB cast $uns targeting $donor;",
    );
    assert_eq!(code, Code::Legal, "graft donor leaves: {out}");
    has(
        &out,
        &[
            "stack.objects = []",
            "$donor.zone = A.hand",
            "$recv.zone = battlefield",
            "$recv.power = 2",
            "$recv.toughness = 2",
        ],
    );

    // CR 122.5, 608.2d, 702.58a: Graft poses no may choice when the receiver left the battlefield.
    let (code, out) = run(
        &state,
        "A cast $recv hold;\nA pass priority;\nB pass priority;\nA pass priority;\nB cast $uns targeting $recv;",
    );
    assert_eq!(code, Code::Legal, "graft receiver leaves: {out}");
    has(
        &out,
        &[
            "stack.objects = []",
            "$donor.zone = battlefield",
            "$donor.power = 2",
            "$donor.toughness = 2",
            "$recv.zone = A.hand",
        ],
    );
}

/// A creature spell whose entry trigger returns up to two target creature
/// cards from the graveyard to the hand (CR 603.3d, 601.2c).
const UP_TO_TWO: &str = "55a0a40c-cb40-469d-9bf3-9c33b378f4f7";
/// A creature card for the graveyard.
const YARD: &str = "32c10a3e-85b0-49af-9b23-81d0b7e407df";

#[test]
fn trigger_target_list_fills_each_slot_and_closes_an_up_to_stage() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 4, black: 1, green: 1 }};\n\
         card oracle \"{UP_TO_TWO}\" as $subject {{ owner = A; controller = A; zone = hand; }}\n\
         card oracle \"{YARD}\" as $first {{ owner = A; zone = graveyard; }}\n\
         card oracle \"{YARD}\" as $second {{ owner = A; zone = graveyard; }}\n\
         card oracle \"{YARD}\" as $third {{ owner = A; zone = graveyard; }}"
    );
    for (list, back) in [
        ("[$first, $second]", ["$first", "$second"]),
        ("[$first]", ["$first", ""]),
    ] {
        let acts = format!(
            "A cast $subject;\nA choose for $subject choice 0 = {list};\n\
             A pass priority;\nB pass priority;\nA pass priority;\nB pass priority;"
        );
        let (code, out) = run(&state, &acts);
        assert_eq!(code, Code::Legal, "{list}\n{out}");
        for h in back.iter().filter(|h| !h.is_empty()) {
            has(&out, &[&format!("{h}.zone = A.hand")]);
        }
    }
}
