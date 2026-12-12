//! Separate `choose` actions for each card of one discard or put-back, and a
//! choice a stack object has yet to pose: the driver leaves a choice to the
//! case's own action (docs/compliance.md#driving).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A land: tap, draw two cards, then discard three cards.
const LOOTER_LAND: &str = "54022a10-c9f0-458d-a0ed-228843cd9a40";
/// A creature with the same tap ability.
const LOOTER: &str = "e08d264d-5731-4e2a-ae6d-5a74ef648575";
/// A sorcery: target player chooses three cards from their hand and puts them on top.
const PUT_BACK: &str = "e3480c8f-15ad-451b-bb34-b129805569e1";
/// A fused split card: target player discards two cards; return a card from your graveyard.
const SPLIT: &str = "eba21e3b-e2b2-4e0b-82e3-f0849943fd89";
/// A mana-value-5 creature with cascade.
const CASCADER: &str = "1f7e85cf-afee-4041-9436-1fb69b4ec292";
/// A mana-value-4 sorcery: draw a card per colour of mana spent, then discard two.
const HIT: &str = "88ed66fc-7068-44a7-b00f-3be22fb500cb";
/// A `{U}{U}` instant: counter target spell.
const COUNTER: &str = "cc187110-1148-4090-bbb8-e205694a39f5";
/// A `{U}` aura: the creature has "{T}: draw a card, then discard a card".
const LOOT_AURA: &str = "8613d71b-4ac9-490d-b883-aefe03bcebce";
/// A `{W}` instant: destroy target enchantment.
const DISENCHANT: &str = "fd591199-9f7a-4147-a150-13279dbb4498";
/// A vanilla 2/2 green creature.
const BEAR: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_discards: no .cards/oracle-grammar; skipped");
    false
}

fn run(state: &str, actions: &str) -> (Code, String) {
    let src = format!(
        "compliance = 5;\nid = \"gx.drive\";\ncase = \"drive\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}\n}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    (code, String::from_utf8(out).expect("UTF-8"))
}

fn has(out: &str, expected: &[&str]) {
    for f in expected {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

fn card(id: &str, alias: &str, owner: &str, zone: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = {owner}; zone = {zone}; }}\n")
}

/// A library, top card last (`bottom_to_top`), of vanilla bears.
fn library(aliases: &[&str], owner: &str) -> String {
    let cards: String = aliases
        .iter()
        .map(|a| format!("card oracle \"{BEAR}\" as ${a}; "))
        .collect();
    format!("zone {owner}.library bottom_to_top {{ {cards}}}\n")
}

fn permanent(id: &str, alias: &str, owner: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = {owner}; controller = {owner}; \
         zone = battlefield; controlled_since = before_current_turn; }}\n"
    )
}

#[test]
fn s1_separate_discards_after_an_activated_draw() {
    if !have_release() {
        return;
    }
    let state = format!(
        "{}{}{}",
        permanent(LOOTER_LAND, "land", "A"),
        card(BEAR, "old", "A", "A.hand"),
        library(&["d1", "d2"], "A"),
    );
    let (code, out) = run(
        &state,
        "A activate $land ability printed 1;\n\
         A choose for $land choice 0 = $old;\n\
         A choose for $land choice 0 = $d1;\n\
         A choose for $land choice 0 = $d2;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$old.zone = A.graveyard", "$d1.zone = A.graveyard", "$d2.zone = A.graveyard"]);
}

#[test]
fn s2_a_second_player_discards_one_card_per_action() {
    if !have_release() {
        return;
    }
    let state = format!(
        "{}{}{}{}{}",
        permanent(LOOTER, "la", "A"),
        permanent(LOOTER, "lb", "B"),
        card(BEAR, "old", "A", "A.hand"),
        library(&["d1", "d2"], "A"),
        library(&["e1", "e2", "e3"], "B"),
    );
    let (code, out) = run(
        &state,
        "A activate $la ability printed 1;\n\
         A choose for $la choice 0 = $old;\n\
         A choose for $la choice 0 = $d1;\n\
         A choose for $la choice 0 = $d2;\n\
         A pass priority;\n\
         B activate $lb ability printed 1;\n\
         B choose for $lb choice 0 = $e3;\n\
         B choose for $lb choice 0 = $e2;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &["$old.zone = A.graveyard", "$e3.zone = B.graveyard", "$e2.zone = B.graveyard"],
    );
}

#[test]
fn s3_put_back_one_card_per_action_across_two_casts() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ green: 10, colorless: 10 }};\n{}{}{}{}{}{}{}",
        card(PUT_BACK, "s1", "A", "A.hand"),
        card(PUT_BACK, "s2", "A", "A.hand"),
        card(BEAR, "h1", "B", "B.hand"),
        card(BEAR, "h2", "B", "B.hand"),
        card(BEAR, "h3", "B", "B.hand"),
        card(BEAR, "h4", "B", "B.hand"),
        card(BEAR, "h5", "B", "B.hand"),
    );
    let (code, out) = run(
        &state,
        "A cast $s1 targeting B;\n\
         B choose for $s1 choice 0 = $h1;\n\
         B choose for $s1 choice 0 = $h2;\n\
         B choose for $s1 choice 0 = $h3;\n\
         A cast $s2 targeting B;\n\
         B choose for $s2 choice 0 = $h4;\n\
         B choose for $s2 choice 0 = $h5;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(
        &out,
        &[
            "$h1.zone = B.library",
            "$h2.zone = B.library",
            "$h3.zone = B.library",
            "$h4.zone = B.library",
            "$h5.zone = B.library",
            "$s1.zone = A.graveyard",
            "$s2.zone = A.graveyard",
        ],
    );
}


#[test]
fn s4_fused_split_discard_one_card_per_action() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ black: 1, green: 1, colorless: 5 }};\n{}{}{}{}",
        card(SPLIT, "split", "A", "A.hand"),
        card(BEAR, "back", "A", "A.graveyard"),
        card(BEAR, "x", "B", "B.hand"),
        card(BEAR, "y", "B", "B.hand"),
    );
    let (code, out) = run(
        &state,
        "A cast $split choosing { mode_group 1 = [mode 3]; target_group 1 = [B]; target_group 2 = [$back]; };\n\
         B choose for $split choice 0 = $x;\n\
         B choose for $split choice 0 = $y;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$x.zone = B.graveyard", "$y.zone = B.graveyard", "$back.zone = A.hand"]);
}

#[test]
fn s5_discards_after_a_cascaded_spell_resolves() {
    if !have_release() {
        return;
    }
    let hit = format!("card oracle \"{HIT}\" as $hit;");
    // Two old cards in hand, no colour spent, so nothing is drawn: both are discarded.
    let state = format!(
        "mana A = {{ red: 5 }};\n{}{}{}zone A.library bottom_to_top {{ {hit} }}\n",
        card(CASCADER, "casc", "A", "A.hand"),
        card(BEAR, "o1", "A", "A.hand"),
        card(BEAR, "o2", "A", "A.hand"),
    );
    let (code, out) = run(
        &state,
        "A cast $casc hold;\n\
         A pass priority;\nB pass priority;\n\
         A choose for $casc choice 0 = $hit;\n\
         A pass priority;\nB pass priority;\n\
         A choose for $hit choice 0 = $o1;\n\
         A choose for $hit choice 0 = $o2;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$o1.zone = A.graveyard", "$o2.zone = A.graveyard", "$hit.zone = A.graveyard"]);
}

#[test]
fn s6_a_cascade_choice_after_its_spell_was_countered() {
    if !have_release() {
        return;
    }
    let hit = format!("card oracle \"{HIT}\" as $hit;");
    let state = format!(
        "mana A = {{ red: 5 }};\nmana B = {{ blue: 2 }};\n{}{}zone A.library bottom_to_top {{ {hit} }}\n",
        card(CASCADER, "casc", "A", "A.hand"),
        card(COUNTER, "ctr", "B", "B.hand"),
    );
    let (code, out) = run(
        &state,
        "A cast $casc hold;\n\
         A pass priority;\n\
         B cast $ctr targeting $casc;\n\
         A choose for $casc choice 0 = $hit;\n\
         A pass priority;\nB pass priority;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$casc.zone = A.graveyard"]);
}

#[test]
fn s7_a_choice_after_the_aura_that_granted_the_ability_left() {
    if !have_release() {
        return;
    }
    let state = format!(
        "mana A = {{ blue: 1, white: 1 }};\n{}{}{}{}{}",
        card(LOOT_AURA, "aura", "A", "A.hand"),
        card(DISENCHANT, "away", "A", "A.hand"),
        permanent(BEAR, "bear", "B"),
        card(BEAR, "x", "B", "B.library"),
        card(BEAR, "y", "B", "B.hand"),
    );
    let (code, out) = run(
        &state,
        "A cast $aura targeting $bear;\n\
         A pass priority;\n\
         B activate $bear ability printed 1 hold;\n\
         B pass priority;\n\
         A cast $away targeting $aura;\n\
         B choose for $bear choice 0 = $x;",
    );
    assert_eq!(code, Code::Legal, "{out}");
    has(&out, &["$aura.zone = A.graveyard", "$x.zone = B.graveyard"]);
}
