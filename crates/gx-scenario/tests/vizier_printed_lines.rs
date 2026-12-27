//! `ability printed N` on cards with a line that is several abilities, or
//! none (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Fading creatures whose second line is an activated ability.
const HYDRA: &str = "8e1d3722-9bd1-4ab7-b4a5-9265fca3aba9";
const RIPPER: &str = "d0653734-9eb7-48c6-9042-65ffdd50fd2a";
/// A prototype creature with flying, then a pump ability.
const ENGINE: &str = "dc8cca38-df2a-4cef-973c-a482505be66f";
/// A "cast or copy" creature with a counter-doubling ability.
const ELITE: &str = "9bc966b3-1b6e-4bea-ab1d-321bc03d2bc7";
/// An offspring creature: any-colour mana, then a counter on itself.
const OFFSPRING: &str = "74868bc0-6081-4f46-a2c6-9521cd5465aa";
const ARTIFACT: &str = "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_printed_lines: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.lines\";\ncase = \"lines\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str, owner: char, more: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = {owner}; controller = {owner}; \
         controlled_since = before_current_turn; zone = battlefield; {more}}}\n"
    )
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

const RESOLVE: &str = "A pass priority;\nB pass priority;";

/// CR 702.32a: fading is one printed line, so the next line is number 2.
#[test]
fn fading_is_one_line() {
    if !have_release() {
        return;
    }
    let fade = "counters = { \"fade\": 3 }; ";
    let state = format!(
        "mana A = {{ colorless: 1 }};\n{}{}",
        card("source", HYDRA, 'A', fade),
        card("victim", BEAR, 'B', ""),
    );
    legal(
        &state,
        &format!("A activate $source ability printed 2 targeting B hold;\n{RESOLVE}"),
        &["B.life = 19"],
    );
    let state = format!(
        "mana A = {{ colorless: 1 }};\n{}{}",
        card("source", RIPPER, 'A', fade),
        card("victim", ARTIFACT, 'B', ""),
    );
    legal(
        &state,
        &format!("A activate $source ability printed 2 targeting $victim hold;\n{RESOLVE}"),
        &["$victim.zone = B.graveyard"],
    );
    // The control: line 1 is fading, which is not activated.
    let (code, out) = run(&state, "A activate $source ability printed 1 targeting $victim;");
    assert_ne!(code, Code::Legal, "{out}");
}

/// CR 719.2: a prototype inset takes no number, while flying does.
#[test]
fn a_prototype_inset_is_not_counted() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 2 }};\n{}",
        card("source", ENGINE, 'A', "")
    );
    legal(
        &state,
        &format!("A activate $source ability printed 2 hold;\n{RESOLVE}"),
        &["$source.power = 6"],
    );
}

/// CR 601.2i, 707.10: "cast or copy" is one printed line, though it is a
/// trigger on each.
#[test]
fn cast_or_copy_is_one_line() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 4, green: 2 }};\n{}",
        card("source", ELITE, 'A', "counters = { \"+1/+1\": 2 }; ")
    );
    legal(
        &state,
        &format!("A activate $source ability printed 2 hold;\n{RESOLVE}"),
        &["$source.counter[\"+1/+1\"] = 4"],
    );
}

/// CR 702.175a: offspring is one printed line, though it is an optional cost
/// and a trigger; the third line is the second tap ability.
#[test]
fn offspring_is_one_line() {
    if !have_release() {
        return;
    }
    legal(
        &card("source", OFFSPRING, 'A', ""),
        &format!("A activate $source ability printed 3 hold;\n{RESOLVE}"),
        &["$source.counter[\"+1/+1\"] = 1"],
    );
    legal(
        &card("source", OFFSPRING, 'A', ""),
        "A activate $source ability printed 2 producing blue;",
        &["$source.tapped = true"],
    );
}

/// Two statics on two lines that lower to one ability, then an untap ability.
const ALERT: &str = "5f657279-cc0f-4431-b517-47bd1c7109b6";
/// An Equipment that gives two abilities on one line, then equip.
const QUIVER: &str = "f1ebccc2-d12a-4440-8a73-86c1bc901feb";
/// "Partner with" and its reminder text, first strike, then a goad ability.
const PARTNER: &str = "f2f8847d-17a8-4c26-8a7a-1bb6c02f2b39";

/// CR 113.1, 702.124j: lines are counted in the text, not in what they lower to.
#[test]
fn lines_are_counted_as_the_text_prints_them() {
    if !have_release() {
        return;
    }
    let on_bear = "targeting $bear";
    let paid = "choosing { sacrifice = $bear; target_group 1 = [$source]; }";
    let shot = "A activate $bear ability printed 1 targeting B;";
    for (id, mana, tapped, act, then, fact) in [
        (
            ALERT,
            "white: 1, blue: 1, colorless: 2",
            true,
            on_bear,
            "",
            "$bear.tapped = false",
        ),
        (QUIVER, "colorless: 5", false, on_bear, shot, "B.life = 19"),
        (PARTNER, "colorless: 2", false, paid, "", "$bear.zone = A.graveyard"),
    ] {
        let state = format!(
            "mana A = {{ {mana} }};\n{}{}",
            card("source", id, 'A', ""),
            card("bear", BEAR, 'A', &format!("tapped = {tapped}; ")),
        );
        let go = |n: u32| format!("A activate $source ability printed {n} {act};");
        legal(&state, &format!("{}\n{then}", go(3)), &[fact]);
        // The control: the line before it is no activated ability.
        let (code, out) = run(&state, &go(2));
        assert_ne!(code, Code::Legal, "{id}: {out}");
    }
}

/// "When it enters and when you sacrifice it" on one line, then "{2}, {T},
/// sacrifice: gain 3 life".
const TWICE: &str = "5fe3aabd-3271-41bf-ae50-f6efaba7c4ae";

/// CR 603.1, 113.1: one printed line that is two triggered abilities takes one
/// number.
#[test]
fn a_line_with_two_triggers_is_one_line() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 2 }};\n{}",
        card("source", TWICE, 'A', "")
    );
    let go = |n: u32| format!("A activate $source ability printed {n};");
    legal(&state, &go(2), &["A.life = 23"]);
    // The control: line 1 is the trigger.
    let (code, out) = run(&state, &go(1));
    assert_ne!(code, Code::Legal, "{out}");
}
