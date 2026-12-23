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
/// A 1/3 creature with menace.
const MENACE: &str = "84557d9d-ee22-46c9-8f4a-62a440fb302f";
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

/// An attacker with menace, a plain one, and three creatures that may block,
/// `$b1` to `$b3` in ascending slots.
fn menace_board() -> String {
    [
        card(MENACE, "horns", "A", ""),
        card(BEAR, "plain", "A", ""),
        card(BEAR, "b1", "B", ""),
        card(BEAR, "b2", "B", ""),
        card(BEAR, "b3", "B", ""),
    ]
    .concat()
}

/// A declaration of blocks is one action checked as a whole, so neither its
/// written order nor the blockers' slots make it illegal: the two blockers of
/// the creature with menace have the third one between them
/// (CR 509.1a, 509.1b, 702.111b).
#[test]
fn menace_blockers_apart_in_slot_order_are_legal_in_every_written_order() {
    if !have_release() {
        return;
    }
    let [x, y, z] = ["$b1 -> $horns", "$b2 -> $plain", "$b3 -> $horns"];
    let mut seen: Option<String> = None;
    for p in [[x, y, z], [x, z, y], [y, x, z], [y, z, x], [z, x, y], [z, y, x]] {
        let act = format!("A attack [$horns, $plain] at B hold;\nB block [{}];", p.join(", "));
        let (code, out) = run(&menace_board(), &act);
        assert_eq!(code, Code::Legal, "{act}\n{out}");
        has(&out, &["B.life = 20"]);
        // Every order is the same declaration.
        assert_eq!(seen.get_or_insert_with(|| out.clone()), &out, "{act}");
    }
}

/// Grouping the pairs hides no fault: one blocker for the creature with menace
/// is illegal, alone or beside a legal block (CR 509.1b, 702.111b).
#[test]
fn one_blocker_for_a_menace_attacker_stays_illegal() {
    if !have_release() {
        return;
    }
    for pairs in ["$b2 -> $horns", "$b1 -> $horns, $b2 -> $plain", "$b1 -> $plain, $b2 -> $horns"] {
        let act = format!("A attack [$horns, $plain] at B hold;\nB block [{pairs}];");
        let (code, out) = once(&menace_board(), &act);
        assert_eq!(code, Code::Illegal, "{pairs}\n{out}");
    }
}

/// A creature whose controller sacrifices it each upkeep unless they pay for it.
const UPKEEP: &str = "92cdcafc-ffeb-436d-b2bd-d6ad895d0e08";

fn end_step(of: &str, next: &str) -> String {
    format!(
        "turn {{ number = 1; active = {of}; phase = ending; step = end; upcoming = [{next}, {of}]; }}\n\
         priority {{ holder = {of}; started_with = {of}; passed = []; }}\n"
    )
}

/// An attack that first reaches the attacker's own payment stops there, and
/// the case pays it (CR 503.1, 603.2, 118.12).
#[test]
fn an_attack_stops_at_the_actors_upkeep_payment() {
    if !have_release() {
        return;
    }
    let state = end_step("B", "A")
        + "mana A = { black: 2, colorless: 2 };\n"
        + &card(UPKEEP, "up", "A", "")
        + &card(BEAR, "a", "A", "");
    let (code, out) = once(&state, "A attack [$a] at B; A payment auto;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$up.zone = battlefield", "$a.tapped = false", "B.life = 20"]);
}

/// A payment nobody can make is declined on the way (CR 118.3): the attack
/// the case repeats after its `payment cancel` is the one declaration.
#[test]
fn an_attack_repeated_after_a_declined_payment_declares_once() {
    if !have_release() {
        return;
    }
    let state = end_step("A", "B")
        + "mana B = { black: 1 };\n"
        + &format!("card oracle \"{BEAR}\" as $drawn {{ owner = B; zone = library; }}\n")
        + &card(UPKEEP, "up", "B", "")
        + &card(BEAR, "b", "B", "");
    let (code, out) = once(
        &state,
        "B attack [$b] at A; B payment cancel; B attack [$b] at A;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$up.zone = B.graveyard", "A.life = 18", "turn.number = 2"]);
}

/// An Aura that gives the enchanted creature an upkeep trigger making a token.
const TOKEN_AURA: &str = "57bc1106-81a0-4d91-94db-25e3a5f989cb";

/// An attack that first reaches the attacking player's own trigger order stops
/// there: the case orders the two abilities, then attacks (CR 503.1, 603.3b).
#[test]
fn an_attack_stops_at_the_actors_own_trigger_order() {
    if !have_release() {
        return;
    }
    let state = end_step("A", "B").replace("phase = ending; step = end", "phase = postcombat_main; step = none")
        + "mana A = { white: 2, colorless: 8 };\n"
        + &format!("card oracle \"{BEAR}\" as $drawn {{ owner = B; zone = library; }}\n")
        + &format!("card oracle \"{TOKEN_AURA}\" as $aura1 {{ owner = A; zone = hand; }}\n")
        + &format!("card oracle \"{TOKEN_AURA}\" as $aura2 {{ owner = A; zone = hand; }}\n")
        + &card(BEAR, "host", "B", "");
    let auras = "A cast $aura1 targeting $host; A cast $aura2 targeting $host;";
    let (code, out) = once(
        &state,
        &format!(
            "{auras} B attack [] at A; B choose for $host choice 0 = ordered [1, 2]; \
             B attack [$host] at A;"
        ),
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$created_token_1.controller = B",
            "$created_token_2.controller = B",
            "A.life = 18",
            "B.attacks_declared = 1",
        ],
    );
    // The case that does not order them leaves the engine's question open.
    let (code, out) = once(&state, &format!("{auras} B attack [$host] at A;"));
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("trigger-order before attackers"), "{out}");
}

/// The other player's attack step on the way holds no attack, since the case
/// writes none (CR 508.1a, 508.8): the attack is made on the actor's own turn.
#[test]
fn the_other_players_attack_step_on_the_way_is_empty() {
    if !have_release() {
        return;
    }
    let state = end_step("A", "B").replace("phase = ending; step = end", "phase = precombat_main; step = none")
        + &format!("card oracle \"{BEAR}\" as $drawn {{ owner = B; zone = library; }}\n")
        + &card(BEAR, "a", "A", "")
        + &card(BEAR, "b", "B", "");
    let (code, out) = once(&state, "B attack [$b] at A;");
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["A.life = 18", "B.life = 20", "$a.tapped = false", "turn.number = 2"]);
}
