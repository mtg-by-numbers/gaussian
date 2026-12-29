//! What a number, a list or a word of a case stands for where one question of the engine is
//! several of the case's, or none (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A vanilla 2/2, a basic land, an artifact and a big vanilla creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const RING: &str = "6ad8011d-3471-4369-9d68-b264cc027487";
const WURM: &str = "6a462a69-3e42-41de-a3aa-a488d9f38d69";
/// Artifacts that go to the graveyard unless a land card is discarded, and a creature that reveals
/// any number of artifact cards.
const DISCARDS: &str = "f3c5978a-70fa-431f-933b-b954bd0db0ea";
const REVEALS: &str = "76bdc626-f51b-420a-ac5c-5ab33772fabe";
/// Moves any number of its counters in its controller's upkeep.
const MOVER: &str = "8e1eff5a-77e8-4ea2-96b8-547504f83b45";
/// Removes any number of counters from among all permanents, then draws and loses that many.
const AMONG: &str = "92ac8aa4-e23c-4ed9-8317-c249a17ce3d2";
/// Removes up to three counters as it enters.
const REMOVER: &str = "36924990-8e3a-434e-bcd1-f03603cb350d";
/// Puts a creature card and/or a land card from the hand onto the battlefield.
const PUTS: &str = "1939679b-ea2e-4a75-b3ce-d7af68437484";
/// Taps X targets as it enters.
const TAPS: &str = "3a024389-91a1-460c-b4e8-3f212d2b8400";
/// Makes a creature a legendary one with a name in its second chapter.
const NAMES: &str = "ef7fce1b-0d95-4f92-a8ad-09d9756fa0e4";
/// An instant with a hybrid cost that sets base power and toughness.
const HYBRID: &str = "013a465b-7034-45fe-bf62-c3d273131ec5";
/// The basic land for its second half.
const ISLAND: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
/// A sorcery with X and a hybrid symbol that asks which colour was spent.
const ASKS: &str = "4db813f4-3bd1-4177-9cf7-6c9799a343c5";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_counts: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.counts\";\ncase = \"counts\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

/// A card of `seat` in `zone`, with `more` said of it.
fn card(alias: &str, id: &str, seat: &str, zone: &str, more: &str) -> String {
    let controller = if zone == "battlefield" {
        format!("controller = {seat}; controlled_since = before_current_turn; ")
    } else {
        String::new()
    };
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = {seat}; {controller}zone = {zone}; {more} }}\n"
    )
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn illegal(state: &str, actions: &str) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Illegal, "{actions}\n{out}");
}

/// CR 614.12a, 118.12: what a permanent's entry is paid with is counted on from 1 for nothing, in a
/// list as in a single number; with nothing to pay with the engine asks nothing, and 1 is right.
#[test]
fn a_list_at_an_entry_price_counts_on_from_one_for_nothing() {
    if !have_release() {
        return;
    }
    let one = [
        "mana A = {};\n".into(),
        card("a", DISCARDS, "A", "hand", ""),
        card("l", LAND, "A", "hand", ""),
        card("b", BEAR, "A", "hand", ""),
    ]
    .concat();
    let cast = "A cast $a;\n";
    let paid = ["$a.zone = battlefield", "$l.zone = A.graveyard"];
    legal(
        &one,
        &format!("{cast}A choose for $a choice 0 = [2];"),
        &paid,
    );
    let unpaid = ["$a.zone = A.graveyard", "$l.zone = A.hand"];
    legal(
        &one,
        &format!("{cast}A choose for $a choice 0 = [1];"),
        &unpaid,
    );
    illegal(&one, &format!("{cast}A choose for $a choice 0 = [3];"));

    let none = [
        "mana A = {};\n".into(),
        card("a", DISCARDS, "A", "hand", ""),
        card("b", BEAR, "A", "hand", ""),
    ]
    .concat();
    for said in ["1", "[1]"] {
        let line = format!("{cast}A choose for $a choice 0 = {said};");
        legal(&none, &line, &["$a.zone = A.graveyard", "$b.zone = A.hand"]);
    }
    illegal(&none, &format!("{cast}A choose for $a choice 0 = [2];"));

    let many = [
        "mana A = { white: 1, blue: 1, colorless: 2 };\n".into(),
        card("a", REVEALS, "A", "hand", ""),
        card("r1", RING, "A", "hand", ""),
        card("r2", RING, "A", "hand", ""),
        card("b", BEAR, "A", "hand", ""),
    ]
    .concat();
    let two = format!("{cast}A choose for $a choice 0 = [2, 3];");
    legal(&many, &two, &["$a.counter[\"+1/+1\"] = 2", "$a.power = 4"]);
    let last = format!("{cast}A choose for $a choice 0 = [3];");
    legal(&many, &last, &["$a.counter[\"+1/+1\"] = 1"]);
}

/// CR 107.1b, 122.5: a number of counters is counted from 1 for none, however few there are; "you
/// may" before it is answered on its own.
#[test]
fn a_number_of_counters_is_counted_from_one_for_none() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { black: 1, colorless: 4 };\n".into(),
        card("s", AMONG, "A", "hand", ""),
        card("x", BEAR, "A", "battlefield", "counters = {\"+1/+1\": 1};"),
        card("y", BEAR, "B", "battlefield", "counters = {\"+1/+1\": 3};"),
        format!(
            "zone A.library bottom_to_top {{ {} }}\n",
            (0..6)
                .map(|i| format!("card oracle \"{LAND}\" as $l{i};"))
                .collect::<String>()
        ),
    ]
    .concat();
    let line = |x: u8, y: u8| {
        format!("A cast $s;\nA choose for $s choice 0 = {x};\nA choose for $s choice 0 = {y};")
    };
    let gone = ["$x.power = 2", "$y.power = 3", "A.life = 17"];
    legal(&state, &line(2, 3), &gone);
    legal(
        &state,
        &line(1, 1),
        &["$x.power = 3", "$y.power = 5", "A.life = 20"],
    );
    illegal(&state, "A cast $s;\nA choose for $s choice 0 = 3;");

    let state = [
        "turn { number = 2; active = B; phase = ending; step = end; upcoming = [A, B]; }\n".into(),
        "priority { holder = B; started_with = B; passed = []; }\n".into(),
        card("m", MOVER, "A", "battlefield", "counters = {\"+1/+1\": 3};"),
        card("x", BEAR, "A", "battlefield", ""),
    ]
    .concat();
    let ask = "B pass priority; A pass priority;\nA choose for $m choice 0 = $x;\n\
               A pass priority; B pass priority;\n";
    let yes = format!("{ask}A choose for $m choice 0 = true;\nA choose for $m choice 0 = 3;");
    legal(&state, &yes, &["$m.power = 1", "$x.power = 4"]);
    let no = format!("{ask}A choose for $m choice 0 = false;");
    legal(&state, &no, &["$m.power = 3", "$x.power = 2"]);
}

/// CR 122.1, 608.2d: the kind of each counter removed may be named after their number, where one
/// kind alone is there; a kind that is not, or one name too few, is refused.
#[test]
fn the_kind_of_each_counter_may_be_named() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { black: 1 };\n".into(),
        card("s", REMOVER, "A", "hand", ""),
        card("x", BEAR, "B", "battlefield", "counters = {\"charge\": 5};"),
        card("y", BEAR, "B", "battlefield", ""),
    ]
    .concat();
    let ask = "A cast $s;\nA choose for $s choice 0 = $x;\nA pass priority;\nB pass priority;\n\
               A choose for $s choice 0 = 3;\n";
    let left = ["$x.counter[\"charge\"] = 3"];
    legal(&state, ask, &left);
    let named = |k: &str| format!("A choose for $s choice 0 = {k};\n");
    let two = format!("{ask}{}{}", named("charge"), named("charge"));
    legal(&state, &two, &left);
    illegal(&state, &format!("{ask}{}", named("time")));
    illegal(&state, &format!("{two}{}", named("charge")));
    // The names say nothing of a second kind, which the engine asks about by itself.
    let state = state.replace("{\"charge\": 5}", "{\"charge\": 3, \"time\": 2}");
    let (code, out) = run(&state, &two);
    assert_eq!(code, Code::Unsupported, "{out}");
}

/// CR 608.2d: after a yes to "a creature card and/or a land card", a list of one card answers every
/// kind: the others are declined.
#[test]
fn one_card_after_a_yes_answers_every_kind() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = {};\n".into(),
        card("s", PUTS, "A", "battlefield", ""),
        card("c", WURM, "A", "hand", ""),
        card("l", LAND, "A", "hand", ""),
        card("r", RING, "A", "hand", ""),
    ]
    .concat();
    let ask = "A attack [$s] at B;\nA choose for $s choice 0 = true;\n";
    let line = |c: &str| format!("{ask}A choose for $s choice 0 = [{c}];");
    legal(
        &state,
        &line("$l"),
        &[
            "$l.zone = battlefield",
            "$c.zone = A.hand",
            "stack.objects = []",
        ],
    );
    legal(
        &state,
        &line("$c"),
        &[
            "$c.zone = battlefield",
            "$l.zone = A.hand",
            "stack.objects = []",
        ],
    );
    legal(
        &state,
        &line("$l, $c"),
        &["$c.zone = battlefield", "$l.zone = battlefield"],
    );
    illegal(&state, &line("$r"));
}

/// CR 601.2c, 603.3d: the targets of a trigger are named at once, so a list with too few ends no case.
#[test]
fn a_list_with_too_few_targets_is_refused() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { blue: 2, colorless: 2 };\n".into(),
        card("s", TAPS, "A", "hand", ""),
        card("x", BEAR, "B", "battlefield", ""),
        card("y", BEAR, "B", "battlefield", ""),
    ]
    .concat();
    let ask = "A cast $s choosing { variable x = 2; };\n";
    illegal(&state, &format!("{ask}A choose for $s choice 0 = [$x];"));
    let both = format!("{ask}A choose for $s choice 0 = [$x, $y];");
    legal(&state, &both, &["$s.zone = battlefield"]);
}

/// CR 201.2, 613.1c: a name an effect gives, which no card of the case has, is told.
#[test]
fn a_name_given_by_an_effect_is_told() {
    if !have_release() {
        return;
    }
    let state = [
        "turn { number = 3; active = A; phase = beginning; step = draw; upcoming = [B, A]; }\n"
            .into(),
        "priority { holder = A; started_with = A; passed = []; }\n".into(),
        card("s", NAMES, "A", "battlefield", "counters = {\"lore\": 1};"),
        card("x", BEAR, "B", "battlefield", ""),
    ]
    .concat();
    let line = "A pass priority; B pass priority;\nA choose for $s choice 0 = $x;\n\
                A pass priority; B pass priority;";
    legal(&state, line, &["$x.name = \"Fenric\"", "$x.power = 6"]);
}

/// CR 107.4e: a case that states no mana casts a spell with hybrid symbols for its cost.
#[test]
fn a_hybrid_cost_is_completed_where_no_mana_is_stated() {
    if !have_release() {
        return;
    }
    let state = [
        card("s", HYBRID, "A", "hand", ""),
        card("x", BEAR, "A", "battlefield", ""),
    ]
    .concat();
    let line = "A cast $s targeting $x;";
    legal(&state, line, &["$x.power = 4", "$s.zone = A.graveyard"]);
    // Either colour pays it, so lands that can are tapped, and floating mana is spent, first.
    let plus = |more: &str| format!("{more}{state}");
    let lands = |id: &str| -> String {
        (0..2).map(|i| card(&format!("l{i}"), id, "A", "battlefield", "")).collect()
    };
    let tapped = ["$x.power = 4", "$l0.tapped = true", "$l1.tapped = true"];
    for id in [ISLAND, LAND] {
        legal(&plus(&lands(id)), line, &tapped);
    }
    // One Island tapped beforehand pays the symbol: only the generic mana is given.
    let one = plus(&card("l0", ISLAND, "A", "battlefield", ""));
    let (code, out) = run(&one, &format!("A activate $l0 ability printed 1;\n{line}"));
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$x.power = 4;\n") && !out.contains("A.mana[0]"), "{out}");
    // A spell that asks which colour was spent is not given one.
    let (code, out) = run(
        &card("s", ASKS, "A", "hand", ""),
        "A cast $s choosing { variable x = 2; };",
    );
    assert_eq!(code, Code::Unsupported, "{out}");
}
