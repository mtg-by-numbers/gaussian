//! Answers the suite gives in another form than the engine asks
//! (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Attacking with enough power, puts a creature card from hand attacking.
const PACK: &str = "058062c7-071b-4b14-903d-ae8d2876b37f";
/// The other attacker of its pack.
const ALLY: &str = "6a462a69-3e42-41de-a3aa-a488d9f38d69";
/// A creature card it may put down.
const DRAGON: &str = "6eef7583-0716-49b5-b70e-8feb0e7c99fb";
/// A planeswalker.
const WALKER: &str = "882619f7-69b4-4ce0-be4e-1e34e608f925";
/// A sorcery that learns.
const LESSON: &str = "6e5b8bb2-9dd8-4986-9d0a-659114be5a2a";
/// A plain artifact to hold or discard.
const TRINKET: &str = "1573f7f9-672c-421a-b1ac-3d0d8aea59ca";
/// An instant that reveals five cards for an opponent to split.
const SPLIT: &str = "437b2dab-15e0-4b9a-a204-58622d37a3b3";
/// A creature that looks at the top card and may exile it.
const PEEK: &str = "012c665c-24b1-49d6-b575-2b4ee1c3a833";
/// A sorcery that exiles X cards from the graveyard as a cost.
const SCRY: &str = "561c68d8-b727-48d8-a832-2e42d1345fac";
const LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_pick_forms: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.forms\";\ncase = \"forms\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn card(alias: &str, id: &str, owner: char, zone: &str) -> String {
    let more = if zone == "battlefield" {
        format!("controller = {owner}; controlled_since = before_current_turn; ")
    } else {
        String::new()
    };
    format!("card oracle \"{id}\" as ${alias} {{ owner = {owner}; {more}zone = {zone}; }}\n")
}

fn legal(state: &str, actions: &str, facts: &[&str]) {
    let (code, out) = run(state, actions);
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

/// CR 508.4: a creature put onto the battlefield attacking is given a player
/// or a planeswalker by name.
#[test]
fn a_defender_is_named() {
    if !have_release() {
        return;
    }
    let state = [
        card("subject", PACK, 'A', "battlefield"),
        card("ally", ALLY, 'A', "battlefield"),
        card("dragon", DRAGON, 'A', "hand"),
        card("walker", WALKER, 'B', "battlefield"),
    ]
    .concat();
    for (defender, hit) in [("$walker", true), ("B", false)] {
        let actions = format!(
            "A attack [$subject, $ally] at B hold;\nA pass priority;\nB pass priority;\n\
             A choose for $subject choice 0 = $dragon;\n\
             A choose for $subject choice 0 = {defender};\nB block [];"
        );
        let (code, out) = run(&state, &actions);
        assert_eq!(code, Code::Legal, "{out}");
        // The planeswalker loses loyalty only when it was named.
        let loyalty = out.lines().find(|l| l.starts_with("$walker.counter"));
        let life = out.lines().find(|l| l.starts_with("B.life"));
        assert!(loyalty.is_some() && life.is_some(), "{out}");
        assert_eq!(life == Some("B.life = 14;"), hit, "{out}");
    }
}

/// CR 701.48a: "learn" is two booleans and a card to the suite.
#[test]
fn learn_takes_two_booleans() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 1, black: 1 }};\n{}",
        [
            card("subject", LESSON, 'A', "hand"),
            card("spare", TRINKET, 'A', "hand"),
            card("kept", TRINKET, 'A', "hand"),
            card("draw", TRINKET, 'A', "library"),
        ]
        .concat()
    );
    let answer = |w: &str| format!("A choose for $subject choice 0 = {w};\n");
    let cast = "A cast $subject;\n".to_owned();
    legal(
        &state,
        &(cast.clone() + &answer("false") + &answer("true") + &answer("$spare")),
        &["$spare.zone = A.graveyard", "$draw.zone = A.hand"],
    );
    legal(
        &state,
        &(cast.clone() + &answer("false") + &answer("false")),
        &["$spare.zone = A.hand", "$draw.zone = A.library"],
    );
    // An empty hand is asked nothing.
    let empty = format!(
        "mana A = {{ colorless: 1, black: 1 }};\n{}",
        card("subject", LESSON, 'A', "hand")
    );
    legal(
        &empty,
        &(cast + &answer("false") + &answer("true")),
        &["$subject.zone = A.graveyard"],
    );
}

/// CR 700.3: the suite's `false` takes the first pile, the one the opponent
/// put together.
#[test]
fn false_is_the_first_pile() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 1, colorless: 3 }};\n{}{}",
        card("subject", SPLIT, 'A', "hand"),
        "zone A.library bottom_to_top {\n\
         card oracle \"b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6\" as $second;\n\
         card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $first;\n}\n",
    );
    for (word, taken, left) in [("false", "first", "second"), ("true", "second", "first")] {
        legal(
            &state,
            &format!(
                "A cast $subject hold;\nA pass priority;\nB pass priority;\n\
                 B choose for $subject choice 0 = [$first];\n\
                 A choose for $subject choice 0 = {word};"
            ),
            &[
                &format!("${taken}.zone = A.hand"),
                &format!("${left}.zone = A.graveyard"),
            ],
        );
    }
}

/// CR 608.2d: naming the card looked at says yes; naming another does not.
#[test]
fn naming_the_card_looked_at_says_yes() {
    if !have_release() {
        return;
    }
    let library = format!(
        "zone A.library bottom_to_top {{\ncard oracle \"{LAND}\" as $lower;\n\
         card oracle \"{BEAR}\" as $top;\n}}\n"
    );
    let source = card("source", PEEK, 'A', "battlefield")
        .replace("zone = battlefield;", "zone = battlefield; tapped = true;");
    let state = format!("mana A = {{ white: 1 }};\n{source}{library}");
    let ask = "A activate $source ability printed 1;\n";
    legal(
        &state,
        &format!("{ask}A choose for $source choice 0 = [$top];"),
        &["$top.zone = exile"],
    );
    let (code, out) = run(&state, &format!("{ask}A choose for $source choice 0 = [$lower];"));
    assert_eq!(code, Code::Illegal, "{out}");
}

/// CR 601.2b, 601.2h: the cards exiled for an announced X are named in the cast.
#[test]
fn cards_exiled_for_x_are_named() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ black: 10, colorless: 10 }};\n{}",
        [
            card("subject", SCRY, 'A', "hand"),
            card("one", TRINKET, 'A', "graveyard"),
            card("two", TRINKET, 'A', "graveyard"),
            card("stays", TRINKET, 'A', "graveyard"),
            card("a", TRINKET, 'A', "library"),
            card("b", TRINKET, 'A', "library"),
        ]
        .concat()
    );
    legal(
        &state,
        "A cast $subject choosing { variable x = 2; exile = $one; exile = $two; };",
        &[
            "$one.zone = exile",
            "$two.zone = exile",
            "$stays.zone = A.graveyard",
            "A.life = 18",
        ],
    );
}
