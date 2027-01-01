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
/// An instant that deals 2.
const SHOCK: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
/// An enchantment that doubles the damage its controller's creatures would deal.
const DOUBLES: &str = "7c340a39-4ee0-4ba1-bb66-6674f8020fda";
/// A creature with protection from odd or even mana values, an enchantment that asks for one of two basic
/// land types, and an artifact that asks for a card type, each chosen as it enters.
const PARITY: &str = "ea66ffa3-d084-434f-91a6-fdff49806285";
const ISLAND_OR_SWAMP: &str = "29ec9b49-fbe5-49ac-8ad6-7159cb88bc66";
const CARD_TYPE: &str = "2a838818-d590-4374-9a63-d9e6381a0f0d";
/// Returns a card, then distributes four counters among what a player controls.
const FOUR: &str = "3e5cd60f-8fef-4152-a957-0a803997b3da";
/// Asks for one or both of a token and counters as it enters.
const BOTH: &str = "c01095ba-b9c9-44e0-97d1-35cc47c4ed04";
/// A creature whose controller chooses an opponent as it enters.
const CHOOSES_OPPONENT: &str = "3c889b2e-380a-4bc4-8d56-5fb12bc7c78b";
/// A creature that gains its controller 2 life the first time they sacrifice another permanent in a turn,
/// and an artifact that sacrifices a creature for mana.
const GAINS_ON_SACRIFICE: &str = "9768d43b-8b3f-4d03-ac1b-e603af832875";
const ALTAR: &str = "4d18bcba-a346-445e-a182-6cc30b7e066d";
/// A creature that returns another card from its controller's graveyard to hand as it dies.
const RETURNS_AS_IT_DIES: &str = "08c595da-9305-42a9-b72f-5ccc546edc01";
const RETURNABLE: &str = "a3a98bc9-caa0-49b7-951c-fe4e4f54e4ba";
/// A creature whose controller chooses a player as it enters; one that pings for 1; an artifact that
/// takes 1 life; a creature whose controller may search for a card as it enters.
const CHOOSES_PLAYER: &str = "112322ad-8f66-4cd4-98a1-f425d61a69ce";
const SEARCHES: &str = "08afc0d7-192f-4ab6-b6a0-c4265cf5e225";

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

/// CR 614.1c: as it enters, odd is counted before even, a basic land type by its place among the five, also
/// where two are offered, and a card type is named.
#[test]
fn a_value_chosen_as_it_enters_is_counted_or_named() {
    if !have_release() {
        return;
    }
    // Protection from the chosen quality: the instant costs one.
    let state = [
        "mana A = { white: 1, colorless: 2 };\nmana B = { red: 1 };\n".into(),
        card("c", PARITY, "A", "hand", ""),
        card("s", SHOCK, "B", "hand", ""),
    ]
    .concat();
    let line = |n: &str| {
        format!(
            "A cast $c;\nA choose for $c choice 0 = {n};\nA pass priority;\nB cast $s targeting $c;"
        )
    };
    illegal(&state, &line("1"));
    legal(&state, &line("2"), &["$c.zone = battlefield"]);
    illegal(&state, "A cast $c;\nA choose for $c choice 0 = 3;");

    let state = [
        "mana A = { green: 2, colorless: 1 };\n".into(),
        card("c", ISLAND_OR_SWAMP, "A", "hand", ""),
    ]
    .concat();
    let line = |n: u8| format!("A cast $c;\nA choose for $c choice 0 = {n};");
    legal(&state, &line(2), &["$c.zone = battlefield"]);
    legal(&state, &line(3), &["$c.zone = battlefield"]);
    illegal(&state, &line(1));

    let state = [
        "mana A = { colorless: 3 };\n".into(),
        card("c", CARD_TYPE, "A", "hand", ""),
    ]
    .concat();
    let line = |w: &str| format!("A cast $c;\nA choose for $c choice 0 = {w};");
    legal(&state, &line("Creature"), &["$c.zone = battlefield"]);
    illegal(&state, &line("Land"));
}

/// CR 608.2d: counters distributed as a spell resolves are told as one division of the whole number.
#[test]
fn counters_distributed_at_a_resolution_are_one_division() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { white: 4, colorless: 1 };\n".into(),
        card("s", FOUR, "A", "hand", ""),
        card("x", BEAR, "A", "graveyard", ""),
        card("y", BEAR, "A", "battlefield", ""),
        card("z", BEAR, "B", "battlefield", ""),
    ]
    .concat();
    let line = |d: &str| {
        format!(
            "A cast $s choosing {{ target_group 1 = [$x]; target_group 2 = [A]; }};\n\
             A choose for $s choice 0 = division [{d}];"
        )
    };
    legal(&state, &line("$x: 3, $y: 1"), &["$x.power = 5", "$y.power = 3"]);
    legal(&state, &line("$y: 1, $x: 3"), &["$x.power = 5", "$y.power = 3"]);
    legal(&state, &line("$y: 4"), &["$x.power = 2", "$y.power = 6"]);
    illegal(&state, &line("$x: 2, $y: 1"));
    illegal(&state, &line("$x: 3, $z: 1"));
}

/// CR 700.2d: one number where one or both modes may be chosen is that mode alone.
#[test]
fn one_mode_of_one_or_both_may_be_all() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { white: 1, colorless: 2 };\n".into(),
        card("s", BOTH, "A", "hand", ""),
        card("x", BEAR, "A", "battlefield", ""),
        card("y", BEAR, "B", "battlefield", ""),
    ]
    .concat();
    let line = |says: &str| format!("A cast $s;\n{says}A pass priority; B pass priority;");
    let one = "A choose for $s choice 0 = 2;\nA choose for $s choice 0 = B;\n";
    legal(&state, &line(one), &["$x.power = 2", "$y.power = 3"]);
}

/// CR 614.12: the only opponent is chosen without asking; a case that names that player for the
/// permanent is right once, and not where it names the chooser or says it twice.
#[test]
fn a_sole_opponent_chosen_on_entry_may_be_named() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { black: 2, colorless: 1 };\n".into(),
        card("c", CHOOSES_OPPONENT, "A", "hand", ""),
    ]
    .concat();
    let line = |says: &str| format!("A cast $c;\nA choose for $c choice 0 = {says};");
    legal(&state, &line("B"), &["$c.zone = battlefield"]);
    illegal(&state, &line("A"));
    illegal(&state, &format!("{}\nA choose for $c choice 0 = B;", line("B")));
    // Named for another permanent, or once the card has been in for a while.
    let with = [state.clone(), card("o", BEAR, "A", "battlefield", "")].concat();
    illegal(&with, "A cast $c;\nA choose for $o choice 0 = B;");
    illegal(&with, "A cast $c;\nA pass priority; B pass priority;\nA choose for $c choice 0 = B;");
    // Asked and answered for one permanent, then named for one that asks nothing.
    let asks = [
        "mana A = { blue: 2, colorless: 2, green: 1 };\n".into(),
        card("n", CHOOSES_PLAYER, "A", "hand", ""),
        card("g", BEAR, "A", "hand", ""),
    ]
    .concat();
    let first = "A cast $n;\nA choose for $n choice 0 = B;\n";
    legal(&asks, first, &["$n.zone = battlefield"]);
    illegal(&asks, &format!("{first}A choose for $n choice 0 = B;"));
    illegal(&asks, &format!("{first}A cast $g;\nA choose for $g choice 0 = B;"));
}

/// CR 605.3b: a mana ability resolves at once, and in a case that holds nothing what an earlier one's
/// cost triggered resolves by the end too; where a spell waits under it, the spell stays.
#[test]
fn a_trigger_of_an_earlier_mana_cost_resolves_by_the_end_unless_held() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = {};\nmana B = {};\n".into(),
        card("v", GAINS_ON_SACRIFICE, "A", "battlefield", ""),
        card("a", ALTAR, "A", "battlefield", ""),
        card("b", ALTAR, "B", "battlefield", ""),
        card("x", BEAR, "A", "battlefield", ""),
        card("y", BEAR, "B", "battlefield", ""),
    ]
    .concat();
    legal(
        &state,
        "A activate $a ability printed 1 choosing { sacrifice = $x; };\nA pass priority;\n\
         B activate $b ability printed 1 choosing { sacrifice = $y; };\nB pass priority;\n\
         A activate $a ability printed 1 choosing { sacrifice = $v; };",
        &["A.life = 22", "stack.objects = []"],
    );
    // With a spell held on the stack, only what the last cost triggered resolves; the spell waits.
    let state = [
        "mana A = { red: 1 };\n".into(),
        card("v", GAINS_ON_SACRIFICE, "A", "battlefield", ""),
        card("a", ALTAR, "A", "battlefield", ""),
        card("x", BEAR, "A", "battlefield", ""),
        card("s", SHOCK, "A", "hand", ""),
    ]
    .concat();
    legal(
        &state,
        "A cast $s targeting B hold;\nA activate $a ability printed 1 choosing { sacrifice = $x; };",
        &["A.life = 22", "B.life = 20", "$s.zone = stack"],
    );
}

/// CR 603.3d: a target another seat names for a trigger of what already resolved is no part of the
/// cast, so the case that ends there leaves the trigger on the stack.
#[test]
fn a_trigger_targeted_by_another_seat_stays_where_the_case_ends() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = {};\nmana B = { red: 1 };\n".into(),
        card("c", RETURNS_AS_IT_DIES, "A", "battlefield", ""),
        card("s", SHOCK, "B", "hand", ""),
        card("d", RETURNABLE, "A", "graveyard", ""),
    ]
    .concat();
    legal(
        &state,
        "B cast $s targeting $c;\nA choose for $c choice 0 = $d;",
        &["$d.zone = A.graveyard", "$c.zone = A.graveyard"],
    );
}

/// CR 616.1: the engine asks no order between equal effects on damage, and a case that names one is
/// not judged right, whether they applied or not.
#[test]
fn an_order_of_effects_on_damage_that_was_not_asked_is_not_named() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { red: 1 };\n".into(),
        card("c", DOUBLES, "A", "battlefield", ""),
        card("d", DOUBLES, "A", "battlefield", ""),
        card("s", SHOCK, "A", "hand", ""),
    ]
    .concat();
    for at in ["A", "B"] {
        let cast = format!("A cast $s targeting {at};\n");
        legal(&state, &cast, &[&format!("{at}.life = 18")]);
        illegal(&state, &format!("{cast}{at} choose for $c choice 0 = 1;"));
    }
}

/// CR 608.2d: an empty or a full division is no answer to a "you may search".
#[test]
fn a_division_answers_no_yes_or_no() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { blue: 1, colorless: 2 };\n".into(),
        card("c", SEARCHES, "A", "hand", ""),
    ]
    .concat();
    for said in ["division []", "division [$c: 1]"] {
        illegal(&state, &format!("A cast $c;\nA choose for $c choice 0 = {said};"));
    }
}

/// An enchantment whose entry looks at ten cards, exiles any number and puts the rest back on top in
/// an order; a creature with enlist that scries when it enlists.
const LOOKS: &str = "2786f210-ec64-46ea-9a7f-b03759fb1dae";
const ENLISTS: &str = "33747a34-79cc-446f-8718-b499bd497687";
/// A Spacecraft that puts a counter of its controller's choice on up to one other artifact at combat.
const VESSEL: &str = "554df866-3dbb-4811-8573-6033481591aa";

/// CR 401.4: a list for the top of a library begins with the top card, also after a look that could
/// have exiled and did not.
#[test]
fn an_order_put_back_on_top_names_the_top_card_first() {
    if !have_release() {
        return;
    }
    let state = [
        "mana A = { blue: 1, colorless: 1 };\n".into(),
        card("k", LOOKS, "A", "hand", ""),
        format!(
            "zone A.library bottom_to_top {{\n card oracle \"{BEAR}\" as $b {{ owner = A; }};\n \
             card oracle \"{SHOCK}\" as $s {{ owner = A; }};\n}}\n"
        ),
    ]
    .concat();
    for [top, under] in [["$b", "$s"], ["$s", "$b"]] {
        let actions = format!(
            "A cast $k;\nA choose for $k choice 0 = [];\nA choose for $k choice 0 = ordered [{top}, {under}];"
        );
        let order = format!("A.library.objects = [{under}, {top}]");
        legal(&state, &actions, &[&order]);
    }
}

/// CR 702.154a, 603.3b: enlist's pump is numbered before what its card does on enlisting, so the list
/// `[1, 2]` puts the scry on top of the stack.
#[test]
fn an_enlist_pump_is_numbered_first_of_its_creature() {
    if !have_release() {
        return;
    }
    let state = [
        card("g", ENLISTS, "A", "battlefield", "controlled_since = before_current_turn;"),
        card("b", BEAR, "A", "battlefield", "controlled_since = before_current_turn;"),
        format!("zone A.library bottom_to_top {{\n card oracle \"{SHOCK}\" as $s {{ owner = A; }};\n}}\n"),
    ]
    .concat();
    let actions = "A attack [$g] at B hold;\nA choose for $g choice 0 = [$b];\n\
                   A choose for $g choice 0 = ordered [1, 2];\nA pass priority;\nB pass priority;\n\
                   A choose for $g choice 0 = ordered [];\nA pass priority;\nB pass priority;";
    legal(&state, actions, &["$b.tapped = true"]);
}

/// CR 608.2d: with nothing to target, no counter kind is asked, and the one the case names is passed
/// over; with no ability of that object, it is not.
#[test]
fn a_counter_kind_for_no_target_is_passed_over() {
    if !have_release() {
        return;
    }
    let state = [
        card("v", VESSEL, "A", "battlefield", "counters = {\"charge\": 8};"),
        card("b", BEAR, "A", "battlefield", ""),
    ]
    .concat();
    let trigger = "A pass priority;\nB pass priority;\nA choose for $v choice 0 = [];\n\
                   A pass priority;\nB pass priority;\n";
    legal(&state, &format!("{trigger}A choose for $v choice 0 = 1;"), &[]);
    let (code, out) = run(&state, &format!("{trigger}A choose for $b choice 0 = 1;"));
    assert_ne!(code, Code::Legal, "{out}");
    let (code, out) = run(&state, "A choose for $v choice 0 = 1;");
    assert_ne!(code, Code::Legal, "{out}");
}
