//! Small edges of the compliance adapter (docs/compliance.md#driving; CR 400.7, 601.2f, 602.2b, 608.2c).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

fn run_once(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.edges\";\ncase = \"edges\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn have_data() -> bool {
    gx_front::ogram::default_dir().is_some()
}

/// A search spell with flashback, two equal basic lands and one other card in the library.
const SEARCH_SPELL: &str = "a823e880-3d5f-4186-a7da-e710a7db583c";
const LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const OTHER: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";

#[test]
fn the_second_of_two_equal_cards_is_found_after_the_other_was_fetched_and_the_library_shuffled() {
    if !have_data() {
        return;
    }
    // CR 400.7, 701.24: the fetched copy is a new object on the battlefield; the
    // handle of the copy left in the shuffled library still names that one.
    let state = format!(
        "card oracle \"{SEARCH_SPELL}\" as $f {{ owner = A; controller = A; zone = hand; }}\n\
         card oracle \"{LAND}\" as $land {{ owner = A; zone = library; }}\n\
         card oracle \"{LAND}\" as $first {{ owner = A; zone = library; }}\n\
         card oracle \"{OTHER}\" as $rest {{ owner = A; zone = library; }}\n\
         mana A = {{ colorless: 6, green: 2 }};"
    );
    let acts = "A cast $f as $normal;\nA choose for $f choice 0 = [$first];\n\
                A cast $f as $cast;\nA choose for $f choice 0 = [$land];";
    let (code, out) = run_once(&state, acts);
    assert_eq!(code, Code::Legal, "{out}");
}

/// A permanent whose activated ability sacrifices a creature; and a creature.
const OUTLET: &str = "f82a4e85-526d-4456-b700-7760043a31be";
const FODDER: &str = "7663ac7c-1de3-4250-b96a-fae9dbd66a27";

#[test]
fn a_cancel_backs_an_activation_out_of_its_open_cost() {
    if !have_data() {
        return;
    }
    let mut state = format!(
        "card oracle \"{OUTLET}\" as $outlet {{ owner = A; controller = A; zone = battlefield; }}\n"
    );
    for i in 1..=3 {
        state += &format!(
            "card oracle \"{FODDER}\" as $f{i} {{ owner = A; controller = A; zone = battlefield; }}\n"
        );
    }
    // CR 602.2b, 734.1: a cost not yet paid is backed out of, and the
    // activation is taken back whole.
    let (code, out) = run_once(&state, "A activate $outlet ability printed 1;\nA payment cancel;");
    assert_eq!(code, Code::Legal, "{out}");
    for f in [
        "$outlet.zone = battlefield",
        "$f1.zone = battlefield",
        "stack.objects = []",
    ] {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
    // Without the cancel the unpaid cost stays an error.
    let (code, out) = run_once(&state, "A activate $outlet ability printed 1;");
    assert_eq!(code, Code::Illegal, "{out}");
}

/// A commander, and a spell that returns a target permanent to its owner's hand.
const COMMANDER: &str = "cfb756dd-6fe1-430a-8f04-8b10cac62a86";
const BOUNCE: &str = "837182db-1bf3-4a2c-bd01-1af9d9873561";

#[test]
fn a_commander_returned_to_hand_stays_there_when_the_case_does_not_say() {
    if !have_data() {
        return;
    }
    // CR 903.9b: the owner may put it into the command zone, and a case that
    // does not say declines.
    let state = format!(
        "mana A = {{ blue: 1 }};\n\
         card oracle \"{COMMANDER}\" as $leader {{ owner = A; controller = A; zone = battlefield; commander = A; }}\n\
         card oracle \"{BOUNCE}\" as $bounce {{ owner = A; controller = A; zone = hand; }}"
    );
    let (code, out) = run_once(&state, "A cast $bounce targeting $leader;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("A.hand.objects = [$leader];"), "{out}");
}

#[test]
fn a_cast_begun_in_steps_is_driven_not_refused() {
    if !have_data() {
        return;
    }
    // CR 601.2: `begin_cast` opens the cast; the next actions are driven on it.
    let state = format!(
        "card oracle \"{SEARCH_SPELL}\" as $f {{ owner = A; controller = A; zone = hand; }}\n\
         card oracle \"{LAND}\" as $first {{ owner = A; zone = library; }}\n\
         card oracle \"{OTHER}\" as $rest {{ owner = A; zone = library; }}\n\
         mana A = {{ colorless: 6, green: 2 }};"
    );
    let acts = "A begin_cast $f;\nA payment cancel;";
    // The step is driven, not refused as unsupported; the cancel is judged by the engine.
    let (code, out) = run_once(&state, acts);
    assert_ne!(code, Code::Unsupported, "{out}");
}

/// A creature Equipment with reconfigure, and a vanilla creature to attach it to.
const RECONFIGURED: &str = "c739e180-2f14-41ed-8e7e-50b7df985f35";
const HOST: &str = "32c10a3e-85b0-49af-9b23-81d0b7e407df";

#[test]
fn reconfigure_counts_as_two_printed_abilities_attach_then_unattach() {
    if !have_data() {
        return;
    }
    // CR 702.151a: one keyword line is two abilities; "printed 3" attaches and
    // "printed 4" unattaches, which only an attached permanent may do.
    let state = format!(
        "mana A = {{ colorless: 8, red: 4 }};\n\
         card oracle \"{RECONFIGURED}\" as $gear {{ owner = A; controller = A; zone = battlefield; }}\n\
         card oracle \"{HOST}\" as $host {{ owner = A; controller = A; zone = battlefield; }}"
    );
    let attach = "A activate $gear ability printed 3 targeting $host;";
    let (code, out) = run_once(&state, &format!("{attach}\nA activate $gear ability printed 4;"));
    assert_eq!(code, Code::Legal, "{out}");
    // Not attached: the unattach ability is there, and its condition fails (CR 602.5b).
    let (code, out) = run_once(&state, "A activate $gear ability printed 4;");
    assert_eq!(code, Code::Illegal, "{out}");
    assert!(!out.contains("no such ability"), "{out}");
}

/// A `{3}{W}` creature with convoke, a green creature, a white creature and a green basic land.
const CONVOKE_WHITE: &str = "edcf36b4-dea4-4314-94da-e0ee5e30cd37";
const GREEN_CREATURE: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const WHITE_CREATURE: &str = "014d00fc-434a-4b06-84b2-afd930677d61";
const GREEN_LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";

fn bf_card(id: &str, alias: &str, extra: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = battlefield;{extra} }}\n")
}

#[test]
fn convoke_without_named_creatures_taps_the_first_legal_set_by_alias() {
    if !have_data() {
        return;
    }
    let convoker = format!("card oracle \"{CONVOKE_WHITE}\" as $convoker {{ owner = A; zone = A.hand; }}\n");
    // CR 702.51a: two legal sets of creatures to convoke, none named by the case;
    // the player may tap either, and the suite taps the first by alias.
    let four_seat = "player C { life = 20; }\nplayer D { life = 20; }\n\
        turn { number = 1; active = A; phase = precombat_main; step = none; upcoming = [B, C, D, A]; }\n";
    let generic = format!(
        "{four_seat}mana A = {{ white: 1, colorless: 1 }};\n{convoker}{}{}{}",
        bf_card(GREEN_CREATURE, "h1", ""),
        bf_card(GREEN_CREATURE, "h2", ""),
        bf_card(GREEN_CREATURE, "h3", ""),
    );
    for acts in ["A cast $convoker;", "A cast $convoker;\nA payment auto;"] {
        let (code, out) = run_once(&generic, acts);
        assert_eq!(code, Code::Legal, "{acts}\n{out}");
        for f in ["$h1.tapped = true;", "$h2.tapped = true;", "$h3.tapped = false;"] {
            assert!(out.contains(f), "{f}\n{out}");
        }
    }
    let named = "A cast $convoker;\nA payment spend white;\nA payment spend colorless;\n\
        A payment activate $h1;\nA payment activate $h3;\nA payment commit;";
    let (code, out) = run_once(&generic, named);
    assert_eq!(code, Code::Legal, "{out}");
    for f in ["$convoker.zone = battlefield;", "$h1.tapped = true;", "$h2.tapped = false;", "$h3.tapped = true;"] {
        assert!(out.contains(f), "{f}\n{out}");
    }

    // Either of two white creatures can pay `{W}`: the first by alias does.
    let colour_ambig = format!(
        "mana A = {{ colorless: 3 }};\n{convoker}{}{}",
        bf_card(WHITE_CREATURE, "w1", ""),
        bf_card(WHITE_CREATURE, "w2", ""),
    );
    let (code, out) = run_once(&colour_ambig, "A cast $convoker;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$w1.tapped = true;\n") && out.contains("$w2.tapped = false;\n"), "{out}");

    let colour_unique = format!(
        "mana A = {{ colorless: 3 }};\n{convoker}{}{}",
        bf_card(WHITE_CREATURE, "w", ""),
        bf_card(GREEN_CREATURE, "g", ""),
    );
    let (code, out) = run_once(&colour_unique, "A cast $convoker;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$w.tapped = true;\n") && out.contains("$g.tapped = false;\n"), "{out}");

    // Mixed lands and creatures: the first helper by alias, or the one the case names.
    let mixed = format!(
        "mana A = {{}};\n{convoker}{}{}{}{}{}",
        bf_card(GREEN_LAND, "l1", ""),
        bf_card(GREEN_LAND, "l2", ""),
        bf_card(GREEN_CREATURE, "g1", ""),
        bf_card(GREEN_CREATURE, "g2", ""),
        bf_card(WHITE_CREATURE, "w", ""),
    );
    let (code, out) = run_once(&mixed, "A cast $convoker;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$g1.tapped = true;\n") && out.contains("$g2.tapped = false;\n"), "{out}");
    let (code, out) = run_once(&mixed, "A cast $convoker;\nA payment activate $g2;\nA payment auto;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$w.tapped = true;\n") && out.contains("$g2.tapped = true;\n") && out.contains("$g1.tapped = false;\n"), "{out}");

    // Zero legal convoke sets stays illegal, never unsupported.
    let unpayable = format!(
        "mana A = {{}};\n{convoker}{}{}",
        bf_card(GREEN_CREATURE, "g1", ""),
        bf_card(GREEN_CREATURE, "g2", ""),
    );
    assert_eq!(run_once(&unpayable, "A cast $convoker;").0, Code::Illegal);

    // A creature that attacks later stays untapped while others can pay.
    let with_atk = format!(
        "mana A = {{ white: 1, colorless: 1 }};\n{convoker}{}{}{}",
        bf_card(GREEN_CREATURE, "atk", " controlled_since = before_current_turn;"),
        bf_card(GREEN_CREATURE, "h1", ""),
        bf_card(GREEN_CREATURE, "h2", ""),
    );
    assert_eq!(run_once(&with_atk, "A cast $convoker;\nA attack [$atk] at B;").0, Code::Legal);
    let with_spare = format!("{with_atk}{}", bf_card(GREEN_CREATURE, "h3", ""));
    let (code, out) = run_once(&with_spare, "A cast $convoker;\nA attack [$atk] at B;");
    assert_eq!(code, Code::Legal, "{out}");
    assert!(out.contains("$h3.tapped = false;\n") && out.contains("B.life = 18;\n"), "{out}");
}
