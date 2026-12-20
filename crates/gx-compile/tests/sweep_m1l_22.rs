//! The M1L-22 sweep compiled, on the release's own JSON for each Oracle id
//! named beside it: 78cb1f05 ("can't be blocked by more than one creature",
//! CR 509.1b), 84275aab ("Clues you control have exalted", CR 702.83a,
//! 613.1f) and 2579e9e0 ("if it had counters on it", CR 603.10a, 603.4).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::statics::Op;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::combat::{Kind, Scope};
use gx_prog::filter::{atom, cmp};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
use gx_prog::spell::cond;

/// 78cb1f05: each creature you control with power 4 or greater can't be
/// blocked by more than one creature.
const BIG: &str = r#"{"abilities":[{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"property":"Power","test":{"args":{"comparison":"GreaterOrEqual","value":{"args":4,"kind":"Constant"}},"kind":"Compare"}},"kind":"Property"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"CombatGroup":{"amount":{"args":1,"kind":"Constant"},"comparison":"LessOrEqual","others_only":false,"participants":{"kind":"Any"},"role":"BlockedAttacker"}},"kind":"Rule"}],"kind":"Ordinary"},"kind":"Static"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":4},{"Color":"Green"}],"power_toughness":[6,5],"subtypes":["Troll"],"supertypes":[]}}"#;

/// 84275aab: Clues you control have exalted.
const CLUES: &str = r#"{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"},{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"action":{"Investigate":{"times":null}},"actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}]},"event":{"ZoneChange":{"from":"Battlefield","objects":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Token"},"kind":"Not"}],"kind":"AllOf"},"to":"Graveyard"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},{"args":{"ability":{"args":{"affected":{"Objects":{"args":{"filter":{"args":[{"args":"Clue","kind":"Subtype"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}},"changes":[{"args":{"args":{"amount":null,"cost":null,"filter":null,"mechanic":"Exalted"},"kind":"Mechanic"},"kind":"GrantAbility"}],"kind":"Ordinary"},"kind":"Static"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"White"},{"Color":"White"}],"power_toughness":[2,5],"subtypes":["Angel","Detective"],"supertypes":[]}}"#;

/// 2579e9e0: whenever another permanent you control leaves the battlefield,
/// if it had counters on it, investigate.
const SLEUTH: &str = r#"{"abilities":[{"args":{"kind":"Flying"},"kind":"Keyword"},{"args":{"ability":{"args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"args":{"operation":{"args":{"action":{"Investigate":{"times":null}},"actor":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Keyword"},"result":4294967295},"kind":"Effect"}]},"event":{"Object":{"event":"LeavesBattlefield","objects":{"args":[{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}],"kind":"AllOf"}}},"intervening_if":{"args":{"filter":{"args":{"comparison":"Greater","kind":null,"value":{"args":0,"kind":"Constant"}},"kind":"Counters"},"object":{"kind":"EventSubject"}},"kind":"ObjectMatches"},"limits":{"per_turn":null,"total":null}},"kind":"Triggered"},"label":null,"reminder":true},"kind":"WithPresentation"}],"characteristics":{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"White"}],"power_toughness":[2,3],"subtypes":["Angel","Advisor"],"supertypes":[]}}"#;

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
        meld: None,
        card: v,
    }
}

fn compile(json: &str) -> Result<Row, String> {
    compile_in(json, &Subtypes::default())
}

fn compile_in(json: &str, st: &Subtypes) -> Result<Row, String> {
    let card = lower::lower(&face_rec(json))?;
    layout::compile(&card, st)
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

/// CR 509.1b, 702.111a: "can't be blocked except by three or more creatures"
/// compiles to a `Kind::MinBlockers` check with `pips[0] == 3`.
#[test]
fn minimum_blockers_compiles_to_a_min_blockers_check() {
    let min3 = BIG
        .replace("LessOrEqual", "GreaterOrEqual")
        .replace(
            r#""args":1,"kind":"Constant""#,
            r#""args":3,"kind":"Constant""#,
        )
        .replace(
            r#""participants":{"kind":"Any"}"#,
            r#""participants":{"args":"Creature","kind":"CardType"}"#,
        );
    let row = compile(&min3).expect("compiles");
    assert_eq!(row.combat.len(), 1);
    let c = &row.combat[0];
    assert_eq!(c.kind, Kind::MinBlockers);
    assert_eq!(c.scope, Scope::YourCreatures);
    assert_eq!(c.pips, [3, 0, 0, 0, 0, 0, 0, 0]);
    assert!(c.by.is_any());
}

/// CR 702.83a, 613.1f: "Clues you control have exalted" compiles whole; the
/// grant is a layer 6 add-keywords part (the exalted signature bit) over the
/// Clue set, so the exalted trigger's layer 6 read counts each instance
/// (CR 702.83b).
#[test]
fn granted_exalted_compiles_to_an_add_keywords_part() {
    let row = compile(CLUES).expect("the whole face compiles");
    assert_eq!(row.statics.len(), 1);
    let parts = &row.statics[0].parts;
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].op, Op::AddKeywords(kw::EXALTED));
    assert_eq!(row.keywords & kw::EXALTED, 0, "the source itself has none");
}

/// CR 603.10a, 603.4: "if it had counters on it" is the trigger row's
/// condition, tested when the leaving event occurs (the subject's counters
/// as it last existed never change, so the resolution recheck has nothing to
/// test again).
#[test]
fn had_counters_compiles_to_the_row_condition() {
    let row = compile(SLEUTH).expect("the whole face compiles");
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.triggers[0].cond.kind, cond::SUBJECT_HAD_COUNTERS);
}

/// CR 603.10a: on an event that does not move its subject off the
/// battlefield there is no last-known state to read, so it refuses.
#[test]
fn had_counters_on_another_event_refuses() {
    let enters = SLEUTH.replace(
        r#""event":{"Object":{"event":"LeavesBattlefield","objects""#,
        r#""event":{"Object":{"event":"EntersBattlefield","objects""#,
    );
    assert_ne!(enters, SLEUTH);
    let r = compile(&enters);
    assert!(r.is_err(), "{:?}", r.map(|_| ()));
}
