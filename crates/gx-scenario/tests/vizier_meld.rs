//! The compliance adapter's names for a melded permanent and for the two
//! cards it separates into (docs/compliance.md#driving; CR 701.42, 713.8).
//! Needs the pinned release (`.cards/oracle-grammar`): without it each test
//! prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A land whose third ability melds it with the creature `PARTNER` into a
/// 7/4.
const FIRST: &str = "0e735ba6-7fd1-4d12-b20c-21525dc1e2b5";
const PARTNER: &str = "7cb29569-48e1-4782-9906-fad155ebfafe";
/// An instant: exile a creature and return it.
const BLINK: &str = "6879f5ce-7a1b-4606-bad1-885779b0d456";
/// A pair that melds as combat begins, into a 5/6.
const COMBAT_FIRST: &str = "852edc00-9d98-427c-9869-7d0c8c121118";
const COMBAT_PARTNER: &str = "1c29ae09-cc93-4a2a-b432-3c78ae01c1ed";

fn have_release() -> bool {
    if gx_front::ogram::default_dir().is_some() {
        return true;
    }
    eprintln!("vizier_meld: no .cards/oracle-grammar; skipped");
    false
}

fn legal(cards: &[(&str, &str, &str)], actions: &str, facts: &[&str]) {
    let cards: String = cards
        .iter()
        .map(|(alias, id, zone)| {
            format!(
                "card oracle \"{id}\" as ${alias} {{ owner = A; controller = A; zone = {zone}; }}\n"
            )
        })
        .collect();
    let src = format!(
        "compliance = 5;\nid = \"gx.meld\";\ncase = \"meld\";\nrules = \"r\";\noracle = \"o\";\n\
         defaults = isolated_action_v3;\nstate {{\n\
         mana A = {{ colorless: 3, red: 2, white: 1 }};\n{cards}}}\nactions {{\n{actions}\n}}\n"
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{actions}\n{out}");
    for f in facts {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}

/// CR 701.42a: the permanent takes the chosen partner's alias, and a second
/// copy of the partner keeps its own.
#[test]
fn the_partner_names_the_melded_permanent() {
    if !have_release() {
        return;
    }
    legal(
        &[
            ("left", FIRST, "battlefield"),
            ("right", PARTNER, "battlefield"),
            ("other", PARTNER, "battlefield"),
        ],
        "A activate $left ability printed 3;\nA choose for $left choice 0 = $other;",
        &[
            "battlefield.objects = [$other, $right]",
            "$other.power = 7",
            "$right.power = 2",
            "exile.objects = []",
        ],
    );
}

/// CR 713.8: the two cards leave and return as two objects. The first card
/// has the name the permanent had; the partner's card has none.
#[test]
fn the_cards_of_a_melded_permanent_separate() {
    if !have_release() {
        return;
    }
    legal(
        &[
            ("blink", BLINK, "hand"),
            ("land", FIRST, "battlefield"),
            ("creature", PARTNER, "battlefield"),
        ],
        "A activate $land ability printed 3;\nA choose for $land choice 0 = $creature;\n\
         A cast $blink targeting $creature;",
        &[
            "battlefield.objects = [$creature, $materialized_component_1]",
            "$creature.card_types = [\"Land\"]",
            "$materialized_component_1.card_types = [\"Creature\"]",
        ],
    );
}

/// CR 608.2d: the only partner is taken with no question asked, and the
/// answer the case gives still names the permanent, which can then attack.
#[test]
fn a_sole_partner_melds_before_its_answer() {
    if !have_release() {
        return;
    }
    legal(
        &[
            ("front", COMBAT_FIRST, "battlefield"),
            ("partner", COMBAT_PARTNER, "battlefield"),
        ],
        "A pass priority;\nB pass priority;\nA pass priority;\nB pass priority;\n\
         A choose for $front choice 0 = $partner;\nA pass priority;\nB pass priority;\n\
         A attack [$partner] at B;",
        &[
            "battlefield.objects = [$partner]",
            "$partner.power = 5",
            "$partner.tapped = true",
        ],
    );
}
