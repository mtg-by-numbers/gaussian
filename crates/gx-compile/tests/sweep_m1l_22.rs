//! The M1L-22 sweep compiled, on the release's own JSON for each Oracle id
//! named beside it: 78cb1f05 ("can't be blocked by more than one creature",
//! CR 509.1b), 84275aab ("Clues you control have exalted", CR 702.83a,
//! 613.1f) and 2579e9e0 ("if it had counters on it", CR 603.10a, 603.4).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::combat::{Kind, Scope};
use gx_prog::filter::{atom, cmp};

/// 78cb1f05: each creature you control with power 4 or greater can't be
/// blocked by more than one creature.
const BIG: &str = r#"{"abilities":[{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"property":"Power","test":{"args":{"comparison":"GreaterOrEqual","value":{"args":4,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"CombatGroup":{"amount":{"args":1,"kind":"Constant"},"comparison":"LessOrEqual","others_only":false,"participants":{"kind":"Any"},"role":"BlockedAttacker"}},"kind":"Rule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Green"}],"power_toughness":[6,5],"subtypes":["Troll"],"supertypes":[]}}"#;

fn face_rec(card_json: &str) -> FaceRec {
    let v = gx_front::json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: v,
    }
}

fn compile(json: &str) -> Result<Row, String> {
    let card = lower::lower(&face_rec(json))?;
    layout::compile(&card, &Subtypes::default())
}

/// CR 509.1b: the whole face compiles to one maximum-blockers check over
/// the controller's creatures, whose `who` is "power 4 or greater" and whose
/// limit rides in the first pip byte.
#[test]
fn one_blocker_compiles_to_a_check_over_your_big_creatures() {
    let row = compile(BIG).expect("the whole face compiles");
    assert_eq!(row.combat.len(), 1);
    let c = &row.combat[0];
    assert_eq!(c.kind, Kind::MaxBlockers);
    assert_eq!(c.scope, Scope::YourCreatures);
    assert_eq!(c.pips, [1, 0, 0, 0, 0, 0, 0, 0]);
    assert!(c.by.is_any(), "no blocker is named, only their number");
    let atoms: Vec<(u8, u8, i16)> = c
        .who
        .atoms
        .iter()
        .take(usize::from(c.who.atoms_n))
        .map(|a| (a.kind, a.cmp, a.value))
        .collect();
    assert!(atoms.contains(&(atom::POWER, cmp::GE, 4)), "{atoms:?}");
}

/// CR 509.1b: the limit is the printed number.
#[test]
fn the_limit_is_the_printed_number() {
    let two = BIG.replace(
        r#""args":1,"kind":"Constant""#,
        r#""args":2,"kind":"Constant""#,
    );
    let row = compile(&two).expect("compiles");
    assert_eq!(row.combat[0].pips[0], 2);
}
