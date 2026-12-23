//! `payment splice`: the cards a case reveals as it casts an Arcane spell
//! (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// Two instants with splice onto Arcane: life, and a card. Life is Arcane.
const LIFE: &str = "e19c0205-67e3-4e44-995b-751e18fdaafd";
const DRAW: &str = "14e23074-95b8-4477-b981-6231c19bacdc";
/// Splices onto an instant or sorcery: a card.
const ONTO_INSTANT: &str = "5b17d3c5-6085-416e-9afd-8ed0639ae7d2";
/// A plain instant that targets a creature, and an Arcane card that splices
/// itself.
const HOST: &str = "5748ebf1-24e3-499d-ab7c-c2cebd462a24";
const VORTEX: &str = "863bb8d8-4571-4775-87e3-d6f3ec88c835";
/// Splices for four cards exiled from the graveyard.
const EXILER: &str = "2447f1f4-3569-4afb-a119-2ad9778eaf39";
/// Basic lands, and a plain creature.
const SWAMP: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
const LAND: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_splice: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.splice\";\ncase = \"splice\";\nrules = \"r\";\noracle = \"o\";\n\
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

const RESOLVE: &str = "A pass priority;\nB pass priority;";

/// CR 702.47a-c: each card named is revealed, stays in hand, and its text is
/// added to the spell. Two are named in the order written.
#[test]
fn named_cards_are_spliced() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 3, green: 3 }};\n{}{}{}{}",
        card("host", LIFE, "hand"),
        card("draw", DRAW, "hand"),
        card("life", LIFE, "hand"),
        card("one", LAND, "library"),
    );
    legal(
        &state,
        &format!(
            "A begin_cast $host;\nA payment splice $draw;\nA payment splice $life;\n\
             A payment auto;\n{RESOLVE}"
        ),
        &[
            "A.life = 26",
            "$draw.zone = A.hand",
            "$life.zone = A.hand",
            "$one.zone = A.hand",
        ],
    );
    // The control: nothing named, nothing added.
    legal(
        &state,
        &format!("A cast $host;\n{RESOLVE}"),
        &["A.life = 23", "$one.zone = A.library"],
    );
}

/// CR 601.2b: a splice written after the targets is still taken, and one paid
/// with cards takes them.
#[test]
fn a_splice_after_the_targets_is_taken() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 2, green: 2, colorless: 4 }};\n{}{}{}{}",
        card("victim", BEAR, "battlefield"),
        card("host", HOST, "hand"),
        card("draw", ONTO_INSTANT, "hand"),
        card("one", LAND, "library"),
    );
    legal(
        &state,
        &format!(
            "A begin_cast $host;\nA choose for $host choice 0 = $victim;\n\
             A payment splice $draw;\nA payment auto;\n{RESOLVE}"
        ),
        &["$draw.zone = A.hand", "$one.zone = A.hand"],
    );
    let gone: String = ["g1", "g2", "g3", "g4"]
        .map(|a| card(a, LAND, "graveyard"))
        .concat();
    let state = format!(
        "mana A = {{ green: 1, colorless: 1 }};\n{}{}{}{}{gone}",
        card("victim", BEAR, "battlefield"),
        card("swamp", SWAMP, "battlefield"),
        card("host", LIFE, "hand"),
        card("text", EXILER, "hand"),
    );
    legal(
        &state,
        &format!(
            "A begin_cast $host;\nA payment splice $text;\n\
             A choose for $host choice 0 = [$victim];\n\
             A choose for $host choice 0 = [$g1, $g2, $g3, $g4];\nA payment auto;\n{RESOLVE}"
        ),
        &[
            "$victim.zone = A.graveyard",
            "$g4.zone = exile",
            "$text.zone = A.hand",
        ],
    );
}

/// CR 702.47a: a card with splice the case does not name is declined, though
/// the spell's targets are given with the cast.
#[test]
fn a_cast_declines_a_splice_it_does_not_name() {
    if !have_release() {
        return;
    }
    let theirs = card("borrowed", BEAR, "battlefield").replace("owner = A;", "owner = B;");
    let state = format!(
        "mana A = {{ blue: 5, green: 1, colorless: 4 }};\n{}{}{theirs}",
        card("ordinary", VORTEX, "hand"),
        card("spliced", VORTEX, "hand"),
    );
    legal(
        &state,
        &format!(
            "A cast $ordinary choosing {{ target_group 1 = [$borrowed]; }}\n{RESOLVE}"
        ),
        &["$borrowed.zone = B.hand", "$spliced.zone = A.hand"],
    );
}

/// CR 702.47a-b: a spell that is not Arcane takes no splice, and a card is
/// revealed once. Both stay refused.
#[test]
fn a_splice_not_offered_is_illegal() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 3, green: 3 }};\n{}{}{}{}",
        card("victim", BEAR, "battlefield"),
        card("host", HOST, "hand"),
        card("arcane", LIFE, "hand"),
        card("draw", DRAW, "hand"),
    );
    for actions in [
        "A begin_cast $host;\nA choose for $host choice 0 = $victim;\n\
         A payment splice $draw;",
        "A begin_cast $arcane;\nA payment splice $draw;\nA payment splice $draw;",
    ] {
        let (code, out) = run(&state, actions);
        assert_eq!(code, Code::Illegal, "{actions}\n{out}");
    }
}

/// CR 601.2b-c, 702.47a: a target named before the splice and again after it is
/// one announcement.
#[test]
fn a_target_said_again_after_the_splice_is_one_target() {
    if !have_release() {
        return;
    }
    legal(
        "mana A = { red: 2, colorless: 2 }; card oracle \"09f75f28-09b9-4a6e-a1b0-671208d274d3\" \
         as $host { owner = A; zone = hand; } card oracle \
         \"2447f1f4-3569-4afb-a119-2ad9778eaf39\" as $text { owner = A; zone = hand; } card \
         oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $victim { owner = B; zone = \
         battlefield; } card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $one { owner = A; \
         zone = graveyard; } card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $two { owner \
         = A; zone = graveyard; } card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as $three \
         { owner = A; zone = graveyard; } card oracle \"14c8f55d-d177-4c25-a931-ebeb9e6062a0\" as \
         $four { owner = A; zone = graveyard; } card oracle \
         \"56719f6a-1a6c-4c0a-8d21-18f7d7350b68\" as $foreign { owner = A; controller = A; zone = \
         battlefield; }",
        "A begin_cast $host; A choose for $host choice 0 = [$foreign]; A payment splice $text; A \
         choose for $host choice 0 = [$foreign]; A choose for $host choice 1 = [$victim]; A \
         choose for $host choice 0 = [$one, $two, $three, $four]; A payment auto; A pass \
         priority; B pass priority;",
        &[
            "$foreign.zone = A.graveyard",
            "$victim.zone = battlefield",
            "$one.zone = exile",
            "$text.zone = A.hand",
        ],
    );
}
