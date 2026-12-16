//! One defender for each attacker: `attack [$a -> $walker, $b] at B` attacks
//! a planeswalker with one creature and the player with another, and the
//! defending players are each attacked player once, a planeswalker's
//! controller counted for it (CR 508.1b, 508.5).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A vanilla 2/2 green creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// A planeswalker.
const WALKER: &str = "de08f5d4-8868-4d0f-8c0e-d0d3a2105581";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_attack: no .cards/oracle-grammar; skipped");
    false
}

fn once(state: &str, act: &str) -> (Code, String) {
    let h = "compliance = 5; id = \"gx.atk\"; case = \"atk\"; rules = \"r\"; oracle = \"o\";";
    let src =
        format!("{h} defaults = isolated_action_v3; state {{ {state} }} actions {{ {act} }}");
    let (code, o) = answer(src.as_bytes());
    (code, String::from_utf8(o).expect("UTF-8"))
}

fn facts(s: &str) -> Vec<&str> {
    s.lines().filter(|l| !l.starts_with("action[")).collect()
}

fn run(state: &str, act: &str) -> (Code, String) {
    let (code, out) = once(state, act);
    if code == Code::Legal {
        let (c2, a2) = once(state, &format!("{act}\ncheckpoint;\nassert_replay;"));
        assert_eq!(c2, code, "{a2}");
        assert_eq!(facts(&a2), facts(&out));
    }
    (code, out)
}

fn card(id: &str, alias: &str, owner: &str, extra: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = {owner}; controller = {owner}; \
         zone = battlefield; controlled_since = before_current_turn; {extra} }}\n"
    )
}

fn has(out: &str, want: &[&str]) {
    for w in want {
        assert!(out.contains(&format!("{w};\n")), "{w} missing from\n{out}");
    }
}

fn board(walker_owner: &str) -> String {
    format!(
        "player C {{ life = 20; }}\n{}{}{}",
        card(BEAR, "x", "A", ""),
        card(BEAR, "y", "A", ""),
        card(WALKER, "w", walker_owner, "counters = {\"loyalty\": 5};"),
    )
}

#[test]
fn one_attacker_at_a_walker_and_one_at_the_player_name_the_controller_once() {
    if !have_release() {
        return;
    }
    let (code, out) = run(&board("B"), "A attack [$x -> $w, $y] at B hold;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["combat.defending_players = [B]"]);
}

#[test]
fn an_attacker_at_another_player_adds_that_player_to_the_defenders() {
    if !have_release() {
        return;
    }
    let (code, out) = run(&board("C"), "A attack [$x -> $w, $y] at B hold;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["combat.defending_players = [B, C]"]);
    let (code, out) = run(&board("C"), "A attack [$x -> C, $y] at B hold;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["combat.defending_players = [B, C]"]);
}

#[test]
fn a_target_that_is_not_a_permanent_is_illegal() {
    if !have_release() {
        return;
    }
    let st = format!("{}{}", board("B"), "card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $z { owner = B; zone = hand; }\n");
    let (code, out) = once(&st, "A attack [$x -> $z] at B hold;");
    assert_eq!(code, Code::Illegal, "{out}");
}

/// A creature with banding (CR 702.22a).
const BANDER: &str = "543af1f4-f93f-4c7f-a067-ad2db599a4ae";

fn bands(ids: &[(&str, &str)]) -> String {
    ids.iter()
        .map(|(id, a)| card(id, a, "A", ""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `band [..]` announces the band after the declaration (CR 508.1e, 702.22c):
/// one with banding and one without may form it, and the attack is legal.
#[test]
fn a_band_of_a_bander_and_a_plain_creature_is_announced() {
    if !have_release() {
        return;
    }
    let st = bands(&[(BANDER, "a"), (BEAR, "b")]);
    let (code, out) = run(&st, "A attack [$a, $b] at B band [$a, $b] hold;");
    assert_eq!(code, Code::Legal, "{out}");
    // Written with the non-bander first: the driver still opens the band with the bander.
    let (code, out) = run(&st, "A attack [$a, $b] at B band [$b, $a] hold;");
    assert_eq!(code, Code::Legal, "{out}");
}

/// Two creatures without banding cannot form a band (CR 702.22c), so the
/// engine does not offer the choice and the case is illegal.
#[test]
fn a_band_without_banding_is_illegal() {
    if !have_release() {
        return;
    }
    let st = bands(&[(BEAR, "a"), (BEAR, "b")]);
    let (code, out) = once(&st, "A attack [$a, $b] at B band [$a, $b] hold;");
    assert_eq!(code, Code::Illegal, "{out}");
}
