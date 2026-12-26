//! The compliance adapter's printed-line numbering and its answer for a line an
//! object does not print (CR 113.1, 602.1; docs/compliance.md "Driving"), on
//! fixtures of our own with Oracle ids our scenarios already use. Needs the
//! pinned release (`.cards/oracle-grammar`): without it each test prints why and
//! passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Creature: a bushido line, then a {B} pump (CR 702.45a).
const BUSHIDO: &str = "23e98711-0b3f-446d-abcc-9b0378178feb";
/// Creature: a graft line, then a {1} grant (CR 702.58a).
const GRAFT: &str = "a65ba9bd-1bc6-41c1-a2a4-04b97a5e9541";
/// Creature: protection from two colours on one line, then three hybrid activations.
const PROTECTION: &str = "9c430b5a-83b6-4f4f-b1d3-5737e1f61947";
/// Equipment: a gift line, an enters trigger, a static, then equip {3} (CR 702.174b).
const GIFT_EQUIPMENT: &str = "2cdc1d82-30dc-4f0a-af20-33dde90269b1";
/// Creature: "flying; flanking" on one line, then suspend 3 (CR 702.62a).
const SEMICOLON: &str = "8dfe5fb5-89f1-42be-9038-40d3c71ce59a";
/// Vanilla 2/2 filler.
const FILLER: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_refusals: no .cards/oracle-grammar; skipped");
    false
}

fn once(state: &str, act: &str) -> (Code, String) {
    let h = "compliance = 5; id = \"gx.rf\"; case = \"rf\"; rules = \"r\"; oracle = \"o\";";
    let src = format!("{h} defaults = isolated_action_v3; state {{ {state} }} actions {{ {act} }}");
    let (code, o) = answer(src.as_bytes());
    (code, String::from_utf8(o).expect("UTF-8"))
}

fn card(id: &str, alias: &str, zone: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = {zone}; }}\n")
}

/// The activation is legal, and again with `checkpoint; assert_replay;`.
fn legal(state: &str, act: &str) {
    let (code, out) = once(state, act);
    assert_eq!(code, Code::Legal, "{out}");
    let (code, out) = once(state, &format!("{act}\ncheckpoint;\nassert_replay;"));
    assert_eq!(code, Code::Legal, "{out}");
}

fn refused(state: &str, act: &str, code: Code, kind: &str) {
    let (got, out) = once(state, act);
    assert_eq!(got, code, "{out}");
    assert!(out.contains(kind), "{kind} missing from {out}");
}

#[test]
fn a_bushido_line_is_one_line() {
    if !have_release() {
        return;
    }
    let st = format!(
        "{}mana A = {{ black: 1 }};\n",
        card(BUSHIDO, "r", "battlefield")
    );
    legal(&st, "A activate $r ability printed 2;");
    refused(
        &st,
        "A activate $r ability printed 1;",
        Code::Unsupported,
        "action:ability-kind",
    );
}

#[test]
fn a_graft_line_is_one_line() {
    if !have_release() {
        return;
    }
    let st = format!(
        "card oracle \"{GRAFT}\" as $src {{ owner = A; controller = A; zone = battlefield; counters = {{ \"+1/+1\": 3 }}; }}\n\
         card oracle \"{FILLER}\" as $t {{ owner = B; controller = B; zone = battlefield; counters = {{ \"+1/+1\": 1 }}; }}\n\
         mana A = {{ colorless: 1 }};\n"
    );
    legal(&st, "A activate $src ability printed 2 targeting $t;");
}

#[test]
fn protection_from_two_colours_is_one_line() {
    if !have_release() {
        return;
    }
    let st = format!(
        "{}mana A = {{ white: 1 }};\n",
        card(PROTECTION, "p", "battlefield")
    );
    legal(&st, "A activate $p ability printed 2;");
    refused(
        &st,
        "A activate $p ability printed 1;",
        Code::Unsupported,
        "action:ability-kind",
    );
}

#[test]
fn a_gift_line_and_its_trigger_are_one_line() {
    if !have_release() {
        return;
    }
    let st = format!(
        "{}{}mana A = {{ colorless: 3 }};\n",
        card(GIFT_EQUIPMENT, "s", "battlefield"),
        card(FILLER, "t", "battlefield")
    );
    legal(&st, "A activate $s ability printed 4 targeting $t;");
}

#[test]
fn a_semicolon_joins_keywords_on_one_line() {
    if !have_release() {
        return;
    }
    let st = format!(
        "{}mana A = {{ white: 1 }};\n",
        card(SEMICOLON, "k", "hand")
    );
    legal(&st, "A activate $k ability printed 2;");
}

#[test]
fn a_line_the_face_does_not_print_is_illegal() {
    if !have_release() {
        return;
    }
    let st = card(FILLER, "v", "battlefield");
    refused(&st, "A activate $v ability printed 1;", Code::Illegal, "no such ability");
    let st = format!(
        "{}mana A = {{ black: 1 }};\n",
        card(BUSHIDO, "r", "battlefield")
    );
    refused(&st, "A activate $r ability printed 3;", Code::Illegal, "no such ability");
}

/// A case that means "illegal" ends at the illegal action; stopping earlier is a
/// mismatch, never the `illegal` the case may expect.
#[test]
fn an_illegal_action_before_more_play_is_not_the_answer_illegal() {
    if !have_release() {
        return;
    }
    let state = card(FILLER, "one", "hand") + &card(FILLER, "two", "hand");
    // B casts a card of A's hand: illegal, and the last play of the case.
    refused(&state, "B cast $one;", Code::Illegal, "illegal");
    refused(&state, "B cast $one; A pass priority; checkpoint;", Code::Illegal, "illegal");
    // More play follows: what the case tests was not reached.
    let kind = "drive:stopped-early: action 1 of 2";
    refused(&state, "B cast $one; A cast $two;", Code::Unsupported, kind);
}
