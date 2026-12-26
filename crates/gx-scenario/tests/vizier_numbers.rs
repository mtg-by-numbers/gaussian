//! Colours, printed options and amounts as the suite numbers them
//! (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// An instant that gives a creature the colour or colours of choice and draws.
const PAINT: &str = "77f34281-6f93-4043-a13d-8d83014e7620";
/// An Aura whose `{0}` ability does the same for the enchanted creature.
const COAT: &str = "988aaf54-2e46-4afc-ae37-b0a01191a1f1";
/// A creature whose ability puts one of two printed counters.
const ARMORER: &str = "5bbd27b1-0afd-4d98-a73c-c348c8f08625";
/// Two cards that ask to pay one or more energy.
const DRAGON: &str = "4f63d306-cc14-405c-8424-d8990c670c74";
const RALLY: &str = "810e1371-e028-47e7-b97e-a627a35932e0";
/// Returns a creature to its owner's hand.
const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// Its controller picks a creature card from an opponent's hand, then scries 1.
const SCRUTINY: &str = "31338e24-a437-4587-acab-cec46be021e7";
const LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_numbers: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.numbers\";\ncase = \"numbers\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str, zone: &str) -> String {
    let controller = if zone == "battlefield" {
        "controller = A; "
    } else {
        ""
    };
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; {controller}zone = {zone}; }}\n")
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

/// CR 105.3, 608.2d: colours are numbered from 1; `true` asks for one more and
/// `false` ends the set.
#[test]
fn a_set_of_colours_is_numbered_from_one() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 1, colorless: 1 }};\n{}{}{}",
        card("paint", PAINT, "hand"),
        card("bear", BEAR, "battlefield"),
        card("top", LAND, "library"),
    );
    let cast = "A cast $paint targeting $bear;";
    let pick = |n: u32| format!("A choose for $paint choice 0 = {n};");
    let word = |w: &str| format!("A choose for $paint choice 0 = {w};");
    for (answers, colours) in [
        (vec![pick(4), word("false")], "[red]"),
        (vec![pick(4), word("true"), pick(2), word("false")], "[blue, red]"),
        (
            vec![
                pick(1),
                word("true"),
                pick(2),
                word("true"),
                pick(3),
                word("true"),
                pick(4),
                word("true"),
                pick(5),
            ],
            "[black, blue, green, red, white]",
        ),
    ] {
        legal(
            &state,
            &format!("{cast}\n{}", answers.join("\n")),
            &[&format!("$bear.colors = {colours}")],
        );
    }
}

/// CR 608.2d: a choice for a permanent that has left changes nothing, so the
/// case leaves it out; one for a permanent still there stays open.
#[test]
fn a_colour_choice_that_changes_nothing_is_closed_at_the_end() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 2 }};\n{}{}{}",
        card("coat", COAT, "hand"),
        card("bear", BEAR, "battlefield"),
        card("remove", BOUNCE, "hand"),
    );
    let ask = "A cast $coat targeting $bear;\nA activate $coat ability printed 2 hold;";
    let pass = "A pass priority;\nB pass priority;";
    legal(
        &state,
        &format!("{ask}\nA cast $remove targeting $bear hold;\n{pass}\n{pass}"),
        &["stack.objects = []", "$bear.zone = A.hand"],
    );
    let (_, out) = run(&state, &format!("{ask}\n{pass}"));
    assert!(!out.contains("stack.objects = [];\n"), "{out}");
}

/// CR 608.2d: the printed options of a pair are numbered from 1.
#[test]
fn a_printed_option_is_numbered_from_one() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n{}{}{}",
        card("armorer", ARMORER, "battlefield"),
        card("bear", BEAR, "battlefield"),
        card("pitch", LAND, "hand"),
    )
    .replace(
        "zone = battlefield; }",
        "zone = battlefield; controlled_since = before_current_turn; }",
    );
    for (n, power, toughness) in [(1, 2, 3), (2, 3, 2)] {
        legal(
            &state,
            &format!(
                "A activate $armorer ability printed 1 hold choosing {{ target_group 1 = [$bear]; \
                 discard = $pitch; }};\nA pass priority;\nB pass priority;\n\
                 A choose for $armorer choice 0 = {n};"
            ),
            &[
                &format!("$bear.power = {power}"),
                &format!("$bear.toughness = {toughness}"),
            ],
        );
    }
}

/// CR 118.12, 107.14: an amount of energy to pay is taken as written, and
/// `cancel decision` pays nothing.
#[test]
fn an_amount_of_energy_is_not_an_option_number() {
    if !have_release() {
        return;
    }
    // Each card gives its controller energy before it asks: two, or one.
    for (id, mana, held) in [(DRAGON, "red: 2", 4), (RALLY, "white: 2", 3)] {
        let state = format!(
            "player A {{ life = 20; counters = {{ \"energy\": 2 }}; }}\n\
             mana A = {{ {mana}, colorless: 4 }};\n{}",
            card("subject", id, "hand"),
        );
        for (answer, paid) in [("A cancel decision;", 0), ("A variables x = 1;", 1)] {
            legal(
                &state,
                &format!("A cast $subject;\n{answer}"),
                &[&format!("A.counter[\"energy\"] = {}", held - paid)],
            );
        }
        // CR 107.14: 0 is not "one or more".
        let (code, out) = run(&state, "A cast $subject;\nA variables x = 0;");
        assert_ne!(code, Code::Legal, "{out}");
    }
}

/// CR 608.2d, 701.22a: the objects on offer are numbered from 1 by alias, not
/// by the order the game holds them in; the number after the last ends an
/// optional pick, and one past that names nothing.
#[test]
fn an_object_on_offer_is_numbered_by_its_alias() {
    if !have_release() {
        return;
    }
    let theirs = |alias: &str| card(alias, BEAR, "hand").replace("owner = A", "owner = B");
    let state = format!(
        "mana A = {{ black: 1 }};\n{}{}{}{}",
        card("look", SCRUTINY, "hand"),
        theirs("zed"),
        theirs("ant"),
        card("top", LAND, "library"),
    );
    let acts = |pick: u32, scry: u32| {
        format!(
            "A cast $look targeting B;\nA choose for $look choice 0 = {pick};\n\
             A choose for $look choice 0 = {scry};"
        )
    };
    legal(&state, &acts(1, 2), &["$ant.zone = B.graveyard", "$zed.zone = B.hand"]);
    legal(&state, &acts(2, 1), &["$zed.zone = B.graveyard", "$ant.zone = B.hand"]);
    // The wrong number is the last action: what follows a refused one is not judged.
    let first = "A cast $look targeting B;\nA choose for $look choice 0 = 3;";
    for acts in [first.to_owned(), acts(1, 3)] {
        assert_eq!(run(&state, &acts).0, Code::Illegal, "{acts}");
    }
}
