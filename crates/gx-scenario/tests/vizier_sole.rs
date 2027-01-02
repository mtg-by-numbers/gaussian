//! Questions with one possible answer, which the engine and the suite ask at
//! different places (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A sorcery that draws and clashes.
const CLASHER: &str = "02f35851-c1be-4162-a6f8-7897325555a7";
/// A creature that clashes as it enters.
const ENTRANT: &str = "c95e75fb-2bf2-431c-b7ca-d84236bffe5c";
/// Two creatures with tribute.
const SNAKE: &str = "ef0c8193-8cbe-409e-9c2e-96b46ffcc420";
const BRUTE: &str = "69a134f2-c0c4-496f-b354-8325437af8ca";
/// Two instants with splice onto Arcane: life, and a card.
const SPLICE_LIFE: &str = "e19c0205-67e3-4e44-995b-751e18fdaafd";
const SPLICE_DRAW: &str = "14e23074-95b8-4477-b981-6231c19bacdc";
/// Two copies of an instant or sorcery whose new targets are optional.
const COPIER: &str = "8f878efc-850f-43d2-a6fe-5ea8d1dd5afb";
const FORK: &str = "a1f55890-31c5-4ed4-a2cd-7a4a9f05f8ca";
/// An Arcane instant that deals 2 damage to any target and splices onto Arcane.
const SPLICE_RAY: &str = "e65a8ab8-84a7-4fe2-b009-ceb87bec6b4e";
/// Instants that choose new targets for an Arcane spell, any spell, or must change one target.
const RETARGET_ARCANE: &str = "07180afc-5c63-42e0-907b-0ed52f777165";
const RETARGET: &str = "74a7d880-5a49-412b-af4d-0b4cdb8453ee";
const MUST_RETARGET: &str = "c68627b1-025c-48c9-9646-98eb2d268e71";
/// Instants that tap up to two target creatures, or destroy a creature.
const TAP_TWO: &str = "9e8e5ad4-05a3-4757-8797-c37bf49506d5";
const DESTROY: &str = "938b4e2c-88d9-4637-bc00-e228920c9a78";
/// A one-mana red instant that deals 2 damage to any target.
const JAB: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// A daybound creature, set up night side up, and two that may transform it.
const DAYBOUND: &str = "64720167-b88b-47f7-bfc1-d5e005c9fd68";
const NIGHT_MOVER: &str = "73a3b9a1-37a0-469a-9557-8c118a1ee78f";
const DAY_MOVER: &str = "29b22d41-4c6e-46de-8553-983d05f12f0f";
/// A sorcery with a discard as additional cost.
const PITCHER: &str = "58f83528-9110-4895-b5ea-51b90af30a8d";
/// A card with a forecast ability that reveals it.
const FORECASTER: &str = "c3416e6c-ec46-410c-ab80-6e8fdb89f42d";
/// Basic lands, as cards to draw, reveal or discard.
const LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_sole: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.sole\";\ncase = \"sole\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str, seat: &str, zone: &str) -> String {
    let controller = if zone == "battlefield" {
        format!("controller = {seat}; ")
    } else {
        String::new()
    };
    format!("card oracle \"{id}\" as ${alias} {{ owner = {seat}; {controller}zone = {zone}; }}\n")
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

/// CR 701.30b: the one opponent is the one to clash with; the case answers the
/// clash's own picks at once. Naming that opponent first still works.
#[test]
fn a_sole_opponent_is_chosen_without_an_answer() {
    if !have_release() {
        return;
    }
    for (id, mana) in [(CLASHER, "blue: 1"), (ENTRANT, "red: 1")] {
        let state = format!(
            "mana A = {{ {mana}, colorless: 1 }};\n{}{}{}{}",
            card("spell", id, "A", "hand"),
            card("one", LAND, "A", "library"),
            card("two", LAND, "A", "library"),
            card("other", BEAR, "B", "library"),
        );
        // The permanent spell's clash is its enter trigger's.
        let pairs = if id == CLASHER { 1 } else { 2 };
        legal(
            &state,
            &format!(
                "A cast $spell hold;\n{}A choose for $spell choice 0 = [];\n\
                 B choose for $spell choice 0 = [];",
                "A pass priority;\nB pass priority;\n".repeat(pairs)
            ),
            &["stack.objects = []"],
        );
    }
}

/// CR 702.104a: the case names the one opponent who is asked for tribute.
#[test]
fn naming_the_sole_tribute_opponent_is_taken() {
    if !have_release() {
        return;
    }
    for (id, mana) in [(SNAKE, "green: 1"), (BRUTE, "red: 1")] {
        let state = format!(
            "mana A = {{ {mana}, colorless: 4 }};\n{}",
            card("subject", id, "A", "hand")
        );
        let cast = "A cast $subject hold;\nA pass priority;\nB pass priority;";
        let ask = "A choose for $subject choice 0 = B;\nB choose for $subject choice 0 = 1;";
        legal(&state, &format!("{cast}\n{ask}"), &["$subject.zone = battlefield"]);
        // Its controller is no opponent.
        let (code, out) = run(&state, &format!("{cast}\nA choose for $subject choice 0 = A;"));
        assert_ne!(code, Code::Legal, "{out}");
    }
}

/// CR 702.47a: splice is optional, and a case that names none declines it.
#[test]
fn an_unnamed_splice_is_declined() {
    if !have_release() {
        return;
    }
    for spliced in [SPLICE_DRAW, SPLICE_LIFE] {
        let state = format!(
            "mana A = {{ blue: 3, green: 3 }};\n{}{}{}",
            card("host", SPLICE_LIFE, "A", "hand"),
            card("other", spliced, "A", "hand"),
            card("top", LAND, "A", "library"),
        );
        legal(
            &state,
            "A cast $host;\nA pass priority;\nB pass priority;",
            &["A.life = 23", "$other.zone = A.hand", "$host.zone = A.graveyard"],
        );
    }
}

/// CR 707.10c: a copy whose controller chooses nothing new keeps its target.
#[test]
fn an_empty_list_keeps_the_copys_target() {
    if !have_release() {
        return;
    }
    for (id, mana) in [(COPIER, "blue: 2"), (FORK, "red: 2")] {
        let state = format!(
            "mana A = {{ {mana}, red: 1 }};\n{}{}",
            card("spell", JAB, "A", "hand"),
            card("copy", id, "A", "hand"),
        );
        let cast = "A cast $spell targeting B hold;\nA cast $copy targeting $spell hold;\n\
                    A pass priority;\nB pass priority;";
        legal(
            &state,
            &format!(
                "{cast}\nA choose for $copy choice 0 = [];\nA pass priority;\nB pass priority;\n\
                 A pass priority;\nB pass priority;"
            ),
            &["B.life = 16", "stack.objects = []"],
        );
    }
}

/// CR 115.7c-d, 707.10c: an empty list at a new-targets question keeps the
/// target already at that place (on a spliced spell, a multi-target copy, or
/// an illegal target kept via `DONE`), while staying illegal at a normal
/// required target or a forced single-target change (CR 115.7a).
#[test]
fn an_empty_list_keeps_a_new_target_of_a_spell_or_copy() {
    if !have_release() {
        return;
    }
    // 1. Spliced spell retargeted: first target changes, second kept by `[]`.
    let spliced = format!(
        "mana A = {{ red: 2, colorless: 2 }};\nmana B = {{ red: 1, colorless: 1 }};\n{}{}{}{}",
        card("ray", SPLICE_RAY, "A", "hand"),
        card("text", SPLICE_RAY, "A", "hand"),
        card("turn", RETARGET_ARCANE, "B", "hand"),
        card("bear", BEAR, "B", "battlefield"),
    );
    legal(
        &spliced,
        "A begin_cast $ray;\nA choose for $ray choice 0 = B;\nA payment splice $text;\n\
         A choose for $ray choice 0 = B;\nA choose for $ray choice 1 = $bear;\n\
         A pass priority;\nB cast $turn targeting $ray hold;\n\
         B pass priority;\nA pass priority;\n\
         B choose for $turn choice 0 = A;\nB choose for $turn choice 1 = [];\n\
         A pass priority;\nB pass priority;",
        &[
            "A.life = 18",
            "B.life = 20",
            "$bear.zone = B.graveyard",
            "$text.zone = A.hand",
        ],
    );
    // 2. Copy of an up-to-two-target spell: `[]` on target 0 keeps it instead
    // of closing the word, so target 1 is still asked and changed.
    let copy_two = format!(
        "mana A = {{ white: 1, blue: 2, colorless: 1 }};\n{}{}{}{}{}",
        card("tap", TAP_TWO, "A", "hand"),
        card("copy", COPIER, "A", "hand"),
        card("one", BEAR, "B", "battlefield"),
        card("two", BEAR, "B", "battlefield"),
        card("three", BEAR, "B", "battlefield"),
    );
    legal(
        &copy_two,
        "A cast $tap hold choosing { target_group 1 = [$one, $two]; };\n\
         A cast $copy targeting $tap hold;\nA pass priority;\nB pass priority;\n\
         A choose for $copy choice 0 = [];\nA choose for $copy choice 1 = $three;\n\
         A pass priority;\nB pass priority;",
        &[
            "$one.tapped = true",
            "$three.tapped = true",
            "$two.tapped = false",
        ],
    );
    // 3. Target 1 left the battlefield (not listed; engine offers `DONE`): `[]`
    // leaves it as it is while target 0 changes.
    let gone = format!(
        "mana A = {{ white: 1, colorless: 1 }};\n\
         mana B = {{ blue: 2, black: 2, colorless: 1 }};\n{}{}{}{}{}{}",
        card("tap", TAP_TWO, "A", "hand"),
        card("rd", RETARGET, "B", "hand"),
        card("kill", DESTROY, "B", "hand"),
        card("one", BEAR, "B", "battlefield"),
        card("two", BEAR, "B", "battlefield"),
        card("three", BEAR, "B", "battlefield"),
    );
    legal(
        &gone,
        "A cast $tap hold choosing { target_group 1 = [$one, $two]; };\nA pass priority;\n\
         B cast $rd targeting $tap hold;\nB cast $kill targeting $two hold;\n\
         B pass priority;\nA pass priority;\n\
         A pass priority;\nB pass priority;\n\
         B choose for $rd choice 0 = $three;\nB choose for $rd choice 1 = [];\n\
         A pass priority;\nB pass priority;",
        &[
            "$three.tapped = true",
            "$one.tapped = false",
            "$two.zone = B.graveyard",
        ],
    );
    // 4. Negative controls: `[]` stays illegal for a normal required target and
    // for a forced target change (CR 115.7a).
    let normal = format!("mana A = {{ red: 1 }};\n{}", card("jab", JAB, "A", "hand"));
    let (code, out) = run(&normal, "A begin_cast $jab;\nA choose for $jab choice 0 = [];");
    assert_eq!(code, Code::Illegal, "{out}");
    let forced = format!(
        "mana A = {{ red: 1 }};\nmana B = {{ blue: 1, red: 1 }};\n{}{}",
        card("jab", JAB, "A", "hand"),
        card("sw", MUST_RETARGET, "B", "hand"),
    );
    let (code, out) = run(
        &forced,
        "A cast $jab targeting B hold;\nA pass priority;\n\
         B cast $sw targeting $jab hold;\nB pass priority;\nA pass priority;\n\
         B choose for $sw choice 0 = [];",
    );
    assert_eq!(code, Code::Illegal, "{out}");
}

/// CR 702.145b, 608.2d: a "may transform" of a daybound permanent changes
/// nothing either way, so the case does not have to answer it.
#[test]
fn a_may_with_one_outcome_is_not_asked() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 4, green: 1, red: 1 }};\n\
         card oracle \"{DAYBOUND}\" as $alpha {{ owner = A; controller = A; zone = battlefield; face = back; }}\n{}{}",
        card("first", NIGHT_MOVER, "A", "hand"),
        card("second", DAY_MOVER, "A", "hand"),
    );
    legal(
        &state,
        "A cast $first;\nA cast $second;\nA choose for $alpha choice 0 = true;",
        &["$second.zone = battlefield"],
    );
}

/// CR 601.2h-i: `payment auto` after the cast is already paid pays nothing and
/// passes nothing.
#[test]
fn auto_after_a_paid_cast_does_nothing() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 2, red: 1 }};\n{}{}{}{}",
        card("spell", PITCHER, "A", "hand"),
        card("pitch", LAND, "A", "hand"),
        card("one", LAND, "A", "library"),
        card("two", LAND, "A", "library"),
    );
    let paid = "A begin_cast $spell;\nA choose for $spell choice 0 = [$pitch];\nA payment auto;";
    let (code, out) = run(&state, paid);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$spell.zone = stack;\n"), "{out}");
    legal(
        &state,
        &format!("{paid}\nA pass priority;\nB pass priority;"),
        &["$spell.zone = A.graveyard", "$one.zone = A.hand"],
    );
}

/// CR 602.2b, 601.2h: after a payment by hand, the leg that only reveals the
/// card itself is paid too.
#[test]
fn a_reveal_leg_closes_after_a_payment_by_hand() {
    if !have_release() {
        return;
    }
    let state = format!(
        "turn {{ number = 2; active = A; phase = beginning; step = upkeep; upcoming = [B, A]; }}\n\
         priority {{ holder = A; started_with = A; passed = []; }}\n\
         mana A = {{ blue: 1 }};\n{}{}{}{}{}",
        card("subject", FORECASTER, "A", "hand"),
        card("a_draw", LAND, "A", "library"),
        card("b_draw", LAND, "B", "library"),
        card("first", LAND, "A", "battlefield"),
        card("second", LAND, "A", "battlefield"),
    );
    legal(
        &state,
        "A activate $subject ability printed 2;\nA payment spend blue;\n\
         A payment activate $first;\nA payment activate $second;\nA payment commit;",
        &["$a_draw.zone = A.hand", "$b_draw.zone = B.hand", "$subject.zone = A.hand"],
    );
}

/// "You may choose not to untap" and a limit of one artifact untapped (CR 502.3).
const STAYS: &str = "c7f20899-2625-4b3a-8bd8-0bcee07ed86e";
const LIMIT: &str = "1201520a-d76a-4c8a-be5c-ff37ffd2c024";

/// Under the limit the step's list takes what untaps, so "tap" must not pick from it.
#[test]
fn tap_is_not_read_from_the_list_of_what_untaps() {
    if !have_release() {
        return;
    }
    let tick = format!(
        "card oracle \"{STAYS}\" as $tick {{ owner = A; controller = A; zone = battlefield; \
         tapped = true; }}\n"
    );
    let state = format!(
        "turn {{ number = 2; active = B; phase = ending; step = end; upcoming = [A, B]; }}\n\
         {tick}{}{}",
        card("one", LAND, "A", "library"),
        card("other", LAND, "B", "library"),
    );
    let actions = "B pass priority;\nA pass priority;\nA choose for $tick choice 0 = tap;";
    legal(&state, actions, &[]);
    // Two such artifacts, so the limit is in the way of one of them.
    let limited = format!(
        "{state}{}{}",
        tick.replace("$tick", "$two"),
        card("field", LIMIT, "B", "battlefield")
    );
    let (code, out) = run(&limited, actions);
    assert_ne!(code, Code::Legal, "{out}");
}
