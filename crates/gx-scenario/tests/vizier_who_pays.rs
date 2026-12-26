//! Which mana and which sources pay for a cast that the case leaves open, in `gx-scenario::vizier`
//! (CR 118.3a, 601.2g, 601.2h; docs/compliance.md#driving).

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

const RED_BURN: &str = "a9d288b8-cdc1-4e55-a0c9-d6edfc95e65d";
const GREEN_CREATURE: &str = "14c8f55d-d177-4c25-a931-ebeb9e6062a0";
const WHITE_CREATURE: &str = "39780477-01ba-40c6-8fe6-2178efb10b92";
const BLUE_CREATURE: &str = "218d9277-c179-4de3-9c7f-79b5a6d4fa38";
const ONE_GREEN: &str = "f88db161-3d00-4f45-b2a4-cbdc4f8e5312";
const CONVOKE_HYBRID: &str = "d709f396-021f-49eb-adb5-374aa790eaae";
const FOREST: &str = "b34bb2dc-c1af-4d77-b0b3-a0fb342a5fc6";
const SWAMP: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";
/// Its coloured mana is for creature spells only.
const CREATURE_LAND: &str = "e3eb6f90-ccfc-41e7-bff6-0b378226bc7e";
/// Asks for {1} when a nontoken creature of its controller dies.
const PAY_ON_DEATH: &str = "693d20e9-ad92-44ad-9190-d247c94660eb";

fn hand(id: &str, alias: &str) -> String {
    format!("card oracle \"{id}\" as ${alias} {{ owner = A; zone = hand; }}\n")
}

fn bf(id: &str, alias: &str) -> String {
    format!(
        "card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = battlefield; \
         controlled_since = before_current_turn; }}\n"
    )
}

fn holds(state: &str, actions: &str, expected: &[&str]) {
    let src = format!(
        "compliance = 5;\nid = \"gx.payer\";\ncase = \"payer\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n{state}}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    for fact in expected {
        assert!(out.contains(&format!("{fact};\n")), "{fact} missing:\n{out}");
    }
}

fn no_cards() -> bool {
    gx_front::ogram::default_dir().is_none()
}

#[test]
fn the_mana_of_the_sources_named_is_spent_when_the_last_one_closes_the_window() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 2, colorless: 1 }};\n{}{}{}{}",
        hand(GREEN_CREATURE, "c"),
        hand(RED_BURN, "burn"),
        bf(FOREST, "forest"),
        bf(SWAMP, "swamp")
    );
    holds(
        &state,
        "A cast $c;\nA payment activate $forest;\nA payment activate $swamp;\nA payment commit;",
        &[
            "$c.zone = battlefield",
            "A.mana[0].kind = red",
            "A.mana[0].amount = 2",
            "A.mana[1].kind = colorless",
            "A.mana[1].amount = 1",
        ],
    );
}

#[test]
fn a_cast_paid_with_helpers_is_done_before_the_next_cast() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ colorless: 3, red: 1 }};\n{}{}{}{}",
        hand(CONVOKE_HYBRID, "c"),
        hand(RED_BURN, "burn"),
        bf(WHITE_CREATURE, "white"),
        bf(BLUE_CREATURE, "blue")
    );
    holds(
        &state,
        "A cast $c;\nA cast $burn targeting B;",
        &["$c.zone = battlefield", "B.life = 18"],
    );
}

#[test]
fn a_cast_taps_no_more_restricted_lands_than_it_needs() {
    if no_cards() {
        return;
    }
    let lands: String = ["l1", "l2", "l3"].map(|a| bf(CREATURE_LAND, a)).concat();
    let state = format!(
        "{}{}{lands}",
        hand(ONE_GREEN, "first"),
        hand(GREEN_CREATURE, "second")
    );
    holds(
        &state,
        "A cast $first;\nA cast $second;",
        &["$first.zone = battlefield", "$second.zone = battlefield"],
    );
}

#[test]
fn a_payment_named_after_a_paid_cast_answers_the_next_question() {
    if no_cards() {
        return;
    }
    let state = format!(
        "mana A = {{ red: 1 }};\n{}{}{}{}",
        hand(RED_BURN, "burn"),
        bf(PAY_ON_DEATH, "asker"),
        bf(GREEN_CREATURE, "bear"),
        bf(FOREST, "forest")
    );
    holds(
        &state,
        "A cast $burn targeting $bear;\nA payment auto;",
        &["$asker.zone = A.hand", "$forest.tapped = true"],
    );
}

