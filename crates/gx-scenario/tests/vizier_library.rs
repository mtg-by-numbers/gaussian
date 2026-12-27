//! The compliance adapter's cards put back into a library: the order of
//! single-card answers and of a list (CR 401.4, 401.2), and the order of cards
//! put into one graveyard (CR 404.3), which the engine does not ask. Needs the pinned release
//! (`.cards/oracle-grammar`): without it each test prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A sorcery: look at the top five cards of the library, one goes to the hand
/// and the rest go back on top in any order (the 701.20e scenario's).
const LOOK_FIVE: &str = "6b7b1a71-812d-4ff5-b38b-94d1cf634143";
/// Three distinct cards to stand in a library.
const LOW: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const MID: &str = "b2c6aa39-2d2a-459c-a555-fb48ba993373";
const TOP: &str = "7663ac7c-1de3-4250-b96a-fae9dbd66a27";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier: no .cards/oracle-grammar; skipped");
    false
}

/// A vanilla creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
/// A sorcery: look at the top four cards of the library, one goes to the hand
/// and the rest go into the graveyard (the 404.3 scenario's).
const LOOK_FOUR_GRAVE: &str = "a6f0dcbc-ca45-4ae8-961e-e42ef8d8a975";
/// A sorcery: look at the top five cards, two go to the hand and the rest go
/// on the bottom in any order.
const LOOK_FIVE_BOTTOM: &str = "2251e34e-4ce8-4452-9dc6-d8cce8583996";
/// A sorcery: a player's chosen artifact cards go from their graveyard to the
/// top of their library in any order.
const RESTORE: &str = "24a78116-d5e0-4e30-b192-d8bffe347a0c";
const ARTIFACT: &str = "17dbbca3-ac1c-4d4e-9618-3e66ac3ccd24";
/// Three more distinct cards, for a library of four.
const LAND_A: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
const LAND_B: &str = "60ba93eb-39e6-4af2-9c66-cd38f72daff2";

/// A game with `library` (bottom to top, `(id, alias)`), `spell` in the hand
/// of A with two blue and two black and two colourless mana, then `actions`.
fn run(library: &[(&str, &str)], spell: &str, actions: &str) -> (Code, String) {
    run_with("", library, spell, actions)
}

/// [`run`] with `more` declared cards.
fn run_with(
    more: &str,
    library: &[(&str, &str)],
    spell: &str,
    actions: &str,
) -> (Code, String) {
    let cards: String = library
        .iter()
        .map(|(id, a)| format!("card oracle \"{id}\" as ${a};\n"))
        .collect();
    let src = format!(
        "compliance = 5;\nid = \"gx.t\";\ncase = \"t\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\nzone A.library bottom_to_top {{\n{cards}}}\n\
         mana A = {{ blue: 2, black: 2, colorless: 2 }};\n\
         card oracle \"{spell}\" as $look {{ owner = A; zone = A.hand; }}\n\
         {more}}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn three() -> [(&'static str, &'static str); 3] {
    [(LOW, "low"), (MID, "mid"), (TOP, "top")]
}

fn four() -> [(&'static str, &'static str); 4] {
    [(LOW, "low"), (MID, "mid"), (TOP, "top"), (BEAR, "bear")]
}

fn library_of(out: &str) -> String {
    out.lines()
        .find(|l| l.starts_with("A.library.objects"))
        .unwrap_or("A.library.objects missing")
        .to_string()
}

#[test]
fn a_list_names_the_cards_from_the_top_down() {
    if !have_release() {
        return;
    }
    // CR 401.4: the first card of the list is the top card; the library reads
    // from the bottom up.
    let (code, out) = run(
        &three(),
        LOOK_FIVE,
        "A cast $look;\nA choose for $look choice 0 = [$top];\n\
         A choose for $look choice 0 = ordered [$low, $mid];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert_eq!(library_of(&out), "A.library.objects = [$mid, $low];", "{out}");
    let (code, out) = run(
        &three(),
        LOOK_FIVE,
        "A cast $look;\nA choose for $look choice 0 = [$top];\n\
         A choose for $look choice 0 = ordered [$mid, $low];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert_eq!(library_of(&out), "A.library.objects = [$low, $mid];", "{out}");
}

#[test]
fn single_answers_name_the_cards_from_the_outer_end_inwards() {
    if !have_release() {
        return;
    }
    // CR 401.4: one card per answer; the first named is the top card, the one
    // left over goes innermost (here the bottom of the three).
    let (code, out) = run(
        &four(),
        LOOK_FIVE,
        "A cast $look;\nA choose for $look choice 0 = $bear;\ncheckpoint;\n\
         A choose for $look choice 0 = $mid;\ncheckpoint;\nA choose for $look choice 0 = $low;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert_eq!(
        library_of(&out),
        "A.library.objects = [$top, $low, $mid];",
        "{out}"
    );
}

#[test]
fn cards_put_into_one_graveyard_together_are_not_ordered() {
    if !have_release() {
        return;
    }
    // CR 404.3: the engine does not ask the owner's order, so a case that
    // orders them has no decision to meet: unsupported, with its own reason.
    let lib = [
        (LAND_A, "outside"),
        (MID, "second"),
        (LOW, "taken"),
        (LAND_B, "high"),
    ];
    let (code, out) = run(
        &lib,
        LOOK_FOUR_GRAVE,
        "A cast $look;\nA choose for $look choice 0 = $taken;\nA choose for $look choice 0 = $high;",
    );
    assert_eq!(code, Code::Unsupported, "{out}");
    assert!(out.contains("engine:graveyard-order"), "{out}");
}

#[test]
fn a_list_for_the_bottom_goes_from_the_top_down() {
    if !have_release() {
        return;
    }
    // CR 401.4: the last card of the list is the bottom card, whether or not
    // the other player has a library.
    let lib = [
        (LAND_A, "outside"),
        (LAND_B, "one"),
        (LOW, "two"),
        (MID, "three"),
        (TOP, "four"),
        (BEAR, "five"),
    ];
    let theirs = format!("card oracle \"{BEAR}\" as $theirs {{ owner = B; zone = B.library; }}\n");
    for more in ["", theirs.as_str()] {
        let (code, out) = run_with(
            more,
            &lib,
            LOOK_FIVE_BOTTOM,
            "A cast $look;\nA choose for $look choice 0 = [$four, $two];\n\
             A choose for $look choice 0 = ordered [$one, $five, $three];",
        );
        assert_eq!(code, Code::Legal, "{out}");
        assert_eq!(
            library_of(&out),
            "A.library.objects = [$three, $five, $one, $outside];",
            "{out}"
        );
    }
}

#[test]
fn a_list_put_back_changes_the_library_once() {
    if !have_release() {
        return;
    }
    // CR 401.4: the cards of one list are one new order of the library,
    // however many the engine asks about.
    let (code, out) = run(
        &four(),
        LOOK_FIVE,
        "A cast $look;\nA choose for $look choice 0 = [$bear];\n\
         A choose for $look choice 0 = ordered [$low, $top, $mid];",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert_eq!(
        library_of(&out),
        "A.library.objects = [$mid, $top, $low];",
        "{out}"
    );
    assert!(out.contains("A.library.identity_epoch = 1;"), "{out}");
}

#[test]
fn a_loop_may_name_every_card() {
    if !have_release() {
        return;
    }
    // CR 608.2c, 101.1: the text gives the order to the caster, who answers for each card, the
    // last one included; the first named is the top card.
    let state = format!(
        "card oracle \"{ARTIFACT}\" as $first {{ owner = B; zone = B.graveyard; }}\n\
         card oracle \"{ARTIFACT}\" as $second {{ owner = B; zone = B.graveyard; }}\n\
         card oracle \"{BEAR}\" as $under {{ owner = B; zone = B.library; }}\n"
    );
    let (code, out) = run_with(
        &state,
        &[],
        RESTORE,
        "A cast $look choosing {\ntarget_group 1 = [B];\ntarget_group 2 = [$first, $second];\n};\n\
         A choose for $look choice 0 = $second;\nA choose for $look choice 0 = $first;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    assert!(
        out.contains("B.library.objects = [$under, $first, $second];"),
        "{out}"
    );
}
