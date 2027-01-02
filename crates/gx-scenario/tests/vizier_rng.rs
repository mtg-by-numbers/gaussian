//! Deterministic RNG fallback on [`CoreEngine`] and `gx_scenario::vizier`:
//! standard `.sc` runs stay strict on an empty tape, while opt-in fallback
//! supplies deterministic `chance` and `shuffle` results and replays cleanly.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::dsl;
use gx_scenario::run::{CoreEngine, Engine, Refusal};
use gx_scenario::vizier::answer;

/// A 2/2 artifact creature with cascade, mana value 3 (the 702.85a scenario's).
const CASCADE: &str = "2afbaa9a-c171-4a8b-90f3-5250d8498356";
/// A vanilla mana value 3 creature (the 702.85a scenario's).
const ELK: &str = "03ce2235-50d9-4f67-b588-166b9b37c664";
/// A vanilla mana value 2 creature (the 702.85a scenario's).
const FOX: &str = "008290c2-499d-425b-9a6c-c4aeb47c33ff";

const SHUFFLE_AND_FLIP: &str = r#"
scenario abstract-rng-fallback
cites 701.24a 705.1
source cr-rule 701.24a
seats 2
format duel
def "Alpha" creature 1/1
def "Beta" creature 2/2
def "Gamma" creature 3/3
def "Delta" creature 4/4
def "Coin Spell" sorcery cost {R} does "FLIP r1, ctx.controller; JUMP_IF r1, #4; GAIN_LIFE ctx.controller, #2; RET; LOSE_LIFE ctx.controller, #2; RET"

[setup]
card p1 library "Alpha" as @a
card p1 library "Beta" as @b
card p1 library "Gamma" as @c
card p1 library "Delta" as @d
card p1 hand "Coin Spell" as @s
mana p1 {R}
card p2 library "Alpha" x 3
turn p1 main1
priority p1

[actions]
p1 op SHUFFLE p1
p1 cast @s
p1 pass
p2 pass
"#;

fn run_actions(eng: &mut CoreEngine, sc: &dsl::Scenario) -> Result<(), Refusal> {
    eng.setup(sc).map_err(|l| l.item)?;
    for step in &sc.steps {
        match &step.item {
            dsl::Step::Act(a) => {
                eng.apply(a)?;
            }
            dsl::Step::Tape(t) => eng.tape(t)?,
            dsl::Step::Expect(_) => {}
        }
    }
    Ok(())
}

fn facts(s: &str) -> Vec<&str> {
    s.lines().filter(|l| !l.starts_with("action[")).collect()
}

#[test]
fn default_core_engine_still_exhausts_on_empty_tape() {
    let sc = dsl::parse(SHUFFLE_AND_FLIP).expect("parse scenario");
    let mut eng = CoreEngine::new();
    let err = run_actions(&mut eng, &sc).expect_err("empty tape must exhaust");
    let Refusal::Refused(msg) = err else {
        panic!("expected refusal, got {err:?}");
    };
    assert!(msg.contains("no `tape shuffle` is left"), "unexpected refusal: {msg}");
}

#[test]
fn fallback_core_engine_shuffles_and_flips_deterministically() {
    let sc = dsl::parse(SHUFFLE_AND_FLIP).expect("parse scenario");
    let mut e1 = CoreEngine::with_rng_fallback(12345);
    let mut e2 = CoreEngine::with_rng_fallback(12345);
    run_actions(&mut e1, &sc).expect("fallback run 1");
    run_actions(&mut e2, &sc).expect("fallback run 2");
    assert_eq!(
        e1.state_blob().expect("game").expect("blob"),
        e2.state_blob().expect("game").expect("blob"),
        "same fallback seed must yield identical store state"
    );
    let r = e1.read().expect("game").expect("read");
    assert_eq!(r.seats[0].library_shuffles, 1);
    assert_eq!(r.seats[1].library_shuffles, 0);
    assert!(r.seats[0].life == 22 || r.seats[0].life == 18);
}

#[test]
fn vizier_random_pick_executes_and_replays_cleanly() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_rng: no .cards/oracle-grammar; skipped");
        return;
    }
    // Declining cascade with two exiled library cards places them on the bottom
    // in a random order (CR 702.85a), requiring a random pick with no scripted tape.
    let state = format!(
        "mana A = {{ green: 1, blue: 1, colorless: 1 }};\n\
         card oracle \"{CASCADE}\" as $c {{ owner = A; zone = A.hand; }}\n\
         zone A.library bottom_to_top {{\n\
           card oracle \"{FOX}\" as $fox;\n\
           card oracle \"{ELK}\" as $elk;\n\
         }}"
    );
    let run_once = |actions: &str| {
        let src = format!(
            "compliance = 5;\nid = \"gx.rng\";\ncase = \"rng\";\nrules = \"r\";\noracle = \"o\";\n\
             defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
        );
        let (code, out) = answer(src.as_bytes());
        (code, String::from_utf8(out).expect("UTF-8"))
    };
    let actions = "A cast $c;\nA choose for $c choice 0 = false;";
    let (code, out) = run_once(actions);
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$fox.zone = A.library;\n"), "{out}");
    assert!(out.contains("$elk.zone = A.library;\n"), "{out}");

    let (code2, replay) = run_once(&format!("{actions}\ncheckpoint;\nassert_replay;"));
    assert_eq!(code2, Code::Legal, "{replay}");
    assert_eq!(facts(&replay), facts(&out));
}

/// The same random bottom order under the id of a corpus case that states the
/// order: refused by name, since a match would be luck. With one card there is
/// nothing to draw and the case is judged (CR 401.4, 702.85a).
#[test]
fn a_case_that_states_a_random_library_order_is_unsupported() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_rng: no .cards/oracle-grammar; skipped");
        return;
    }
    let run = |id: &str, elk: bool| {
        let elk = if elk {
            format!("card oracle \"{ELK}\" as $elk;")
        } else {
            String::new()
        };
        let src = format!(
            "compliance = 5; id = \"{id}\"; case = \"r\"; rules = \"r\"; oracle = \"o\"; \
             defaults = isolated_action_v3; state {{ \
             mana A = {{ green: 1, blue: 1, colorless: 1 }}; \
             card oracle \"{CASCADE}\" as $c {{ owner = A; zone = A.hand; }} \
             zone A.library bottom_to_top {{ card oracle \"{FOX}\" as $fox; {elk} }} }} \
             actions {{ A cast $c; A choose for $c choice 0 = false; }}"
        );
        let (code, out) = answer(src.as_bytes());
        (code, String::from_utf8(out).expect("UTF-8"))
    };
    let listed = "foundation.effects.hideaway_inspect_four";
    let (code, out) = run(listed, true);
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("rng:library-order"), "{out}");
    let (code, out) = run(listed, false);
    assert_eq!(code, Code::Legal, "{out}");
    let (code, out) = run("gx.rng3", true);
    assert_eq!(code, Code::Legal, "{out}");
}

/// An artifact whose activation discards a card at random (`{3}`, target
/// creature gets +2/+2).
const RANDOM_DISCARD: &str = "aa2970c8-f2ea-4e06-8b8f-ec89af0012a0";
/// A vanilla 2/2 green creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn discard(hand: u32) -> Option<(Code, String)> {
    gx_front::ogram::default_dir()?;
    let cards: String = (0..hand)
        .map(|i| format!("card oracle \"{FOX}\" as $c{i} {{ owner = A; zone = A.hand; }}\n"))
        .collect();
    let state = format!(
        "mana A = {{ colorless: 3 }};\n\
         card oracle \"{RANDOM_DISCARD}\" as $h {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{BEAR}\" as $t {{ owner = A; controller = A; zone = battlefield; }}\n{cards}"
    );
    let src = format!(
        "compliance = 5;\nid = \"gx.rng2\";\ncase = \"rng\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n\
         A activate $h ability printed 1 targeting $t;\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    Some((code, String::from_utf8(out).expect("UTF-8")))
}

#[test]
fn a_random_discard_that_picks_between_cards_is_unsupported() {
    // Which of two cards goes depends on the corpus's own generator
    // (`sha256_case_id_v1`), which the adapter does not implement.
    let Some((code, out)) = discard(2) else {
        eprintln!("vizier_rng: no .cards/oracle-grammar; skipped");
        return;
    };
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("rng:sha256-case-id"), "{out}");
    // A hand of one has one outcome whatever the draw.
    let (code, out) = discard(1).expect("release");
    assert_eq!(code, Code::Legal, "{out}");
}

/// A discard at random that takes the card the case casts next under one seed
/// and not another decides whether the case is legal: refused by name, as an
/// observation a draw decides is (CR 701.9a).
#[test]
fn an_illegal_answer_a_random_draw_decides_is_refused() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_rng: no .cards/oracle-grammar; skipped");
        return;
    }
    // Several ids, so the seeds differ: whichever card goes, no answer is
    // the plain `illegal` of a card that is not in hand.
    for id in ["a", "b", "c", "d", "e", "f"] {
        let src = format!(
            "compliance = 5; id = \"gx.{id}\"; case = \"{id}\"; rules = \"r\"; oracle = \"o\"; \
             defaults = isolated_action_v3; state {{ mana A = {{ colorless: 3, black: 2 }}; \
             card oracle \"0880b36a-6141-4955-b532-cf88daca0869\" as $source {{ owner = A; \
             controller = A; zone = battlefield; }} \
             card oracle \"32c10a3e-85b0-49af-9b23-81d0b7e407df\" as $target {{ owner = A; \
             controller = A; zone = battlefield; }} \
             card oracle \"17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24\" as $first {{ owner = A; \
             zone = hand; }} }} actions {{ A activate $source ability printed 1 targeting $target; \
             A cast oracle \"938b4e2c-88d9-4637-bc00-e228920c9a78\" as $kill targeting $target; }}"
        );
        let (code, out) = answer(src.as_bytes());
        let out = String::from_utf8(out).expect("UTF-8");
        assert_eq!(code, Code::Unsupported, "{id}: {out}");
        assert!(out.contains("rng:sha256-case-id"), "{id}: {out}");
    }
}
