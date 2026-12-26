//! Questions the suite leaves to its runner or answers one list at a time: a
//! payment no line of the case makes, and the target words of one ability
//! (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// An enchantment: creatures attacking, its controller may pay {1}{R}.
const ROAR: &str = "a0753b28-e693-4f5b-a4e4-846e933058d3";
/// A creature: its controller attacking may pay {1}{R}, and when they do a
/// target creature can't block (CR 603.12).
const MAZE: &str = "00a9bdd0-8a39-4489-bd42-2ac92e550781";
/// An enchantment: as it enters, for each opponent up to one target nonland
/// permanent of theirs is exiled.
const GRASP: &str = "1b26a54f-6c27-4940-b77e-2a66175c5eff";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const RED_LAND: &str = "a3fb7228-e76b-4e96-a40e-20b5fed75685";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_open_asks: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.asks\";\ncase = \"asks\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn there(alias: &str, id: &str, seat: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = {seat}; controller = {seat}; \
         zone = battlefield; controlled_since = before_current_turn; }}\n"
    )
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn attack(watcher: &str) -> String {
    [
        there("watcher", watcher, "A"),
        there("bear", BEAR, "A"),
        there("wall", BEAR, "B"),
        there("r1", RED_LAND, "A"),
        there("r2", RED_LAND, "A"),
    ]
    .concat()
}

const ASKED: &str = "A attack [$bear] at B hold;\nA pass priority;\nB pass priority;";

/// CR 118.12: a payment asked and answered by no line of the case is made
/// before the next action; `payment cancel` still declines it.
#[test]
fn a_payment_the_case_does_not_answer_is_made() {
    if !have_release() {
        return;
    }
    let state = attack(ROAR);
    legal(
        &state,
        &format!("{ASKED}\nA pass priority;\nB pass priority;"),
        &["$r1.tapped = true", "$r2.tapped = true"],
    );
    legal(
        &state,
        &format!("{ASKED}\nA payment cancel;\nA pass priority;\nB pass priority;"),
        &["$r1.tapped = false", "$r2.tapped = false"],
    );
}

/// CR 118.12, 603.12: naming the target of what the payment sets off makes the
/// payment first.
#[test]
fn a_target_named_at_a_payment_pays_and_then_chooses() {
    if !have_release() {
        return;
    }
    let state = attack(MAZE);
    let chosen = format!("{ASKED}\nA choose for $watcher choice 0 = $wall;");
    legal(&state, &chosen, &["$r1.tapped = true", "$r2.tapped = true"]);
    let block = format!(
        "{chosen}\nA pass priority;\nB pass priority;\nA pass priority;\nB pass priority;\n\
         B block [$wall -> $bear];"
    );
    assert_eq!(run(&state, &block).0, Code::Illegal, "the target can't block");
}

/// CR 601.2c, 603.3d: an ability with a target word for each opponent takes a
/// list for each word; a word no list answers is left unchosen.
#[test]
fn each_target_word_takes_its_own_list() {
    if !have_release() {
        return;
    }
    let state = [
        "turn { number = 2; active = A; phase = precombat_main; step = none; \
         upcoming = [B, C, A]; }\nmana A = { white: 2, colorless: 1 };\n\
         player A { }\nplayer B { }\nplayer C { }\n"
            .to_string(),
        format!("card oracle \"{GRASP}\" as $grasp {{ owner = A; zone = hand; }}\n"),
        there("one", BEAR, "B"),
        there("two", BEAR, "C"),
    ]
    .concat();
    let pass = "A pass priority;\nB pass priority;\nC pass priority;";
    let first = "A cast $grasp;\nA choose for $grasp choice 0 = [$one];";
    legal(
        &state,
        &format!("{first}\nA choose for $grasp choice 1 = [$two];\n{pass}"),
        &["$one.zone = exile", "$two.zone = exile"],
    );
    legal(
        &state,
        &format!("{first}\n{pass}"),
        &["$one.zone = exile", "$two.zone = battlefield"],
    );
}
