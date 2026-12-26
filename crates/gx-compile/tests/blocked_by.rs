//! "The objects can't be blocked by objects that pass the filter"
//! (CR 509.1b) compiles to one combat check: the static's own source serves
//! `SelfOnly` with no `who`, the object it is attached to serves `Attached`
//! with no `who`, a battlefield set of "you control" serves `YourCreatures`
//! with `who` that set, any other battlefield set that reads only the object
//! serves `AllCreatures` with `who` that set, and the printed filter is the
//! check's `by`, read on the attacker's and the blocker's current
//! characteristics. A set naming another object refuses
//! `engine:blocked by scope`, and a game-state
//! condition `engine:blocked by condition`; an effect that makes one is
//! `blocked_by_effect.rs`'s.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::ir::change::Change;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::filter::{atom, cmp};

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

/// A card whose one static is `change` over `affected`: an enchantment.
fn card(affected: &str, change: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Enchantment"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 0}}]
            }},
            "abilities": [{{
                "kind": "Static",
                "args": {{
                    "kind": "Ordinary",
                    "affected": {affected},
                    "changes": [{change}]
                }}
            }}]
        }}"#
    )
}

/// The source itself (`this creature`).
const THIS: &str = r#"{"Objects": {"kind": "One", "args": {"kind": "Source"}}}"#;

/// Creatures whose controller is the source's controller, with the subtype
/// `Wall`: the set a static over others serves (CR 509.1b).
const YOUR_WALLS: &str = r#"{"Objects": {"kind": "Zone", "args": {"kind": "Permanent", "scope": {"Shared": "Battlefield"}, "filter": {"kind": "AllOf", "args": [
    {"kind": "CardType", "args": "Creature"},
    {"kind": "ControlledBy", "args": {"kind": "One", "args": {"kind": "AbilityController"}}},
    {"kind": "Subtype", "args": "Wall"}]}}}}"#;

/// Every creature on the battlefield: no "you control", so `AllCreatures` with `who`.
const EVERY_CREATURE: &str = r#"{"Objects": {"kind": "Zone", "args": {"kind": "Permanent", "scope": {"Shared": "Battlefield"}, "filter": {"kind": "CardType", "args": "Creature"}}}}"#;

/// Power 2 or less (CR 208.1).
const SMALL: &str = r#"{"kind": "Property", "args": {"property": "Power", "test": {"kind": "Compare", "args": {"comparison": "LessOrEqual", "value": {"kind": "Constant", "args": 2}}}}}"#;

/// `{"kind": "Rule", "args": {"Prohibit": {"BeBlocked": <filter>}}}`.
fn blocked_by(filter: &str) -> String {
    let mut s = String::from(r#"{"kind": "Rule", "args": {"Prohibit": {"BeBlocked": "#);
    s.push_str(filter);
    s.push_str("}}}");
    s
}

fn compile(json: &str) -> Result<Row, String> {
    let card = lower::lower(&face_rec(json))?;
    layout::compile(&card, &Subtypes::default())
}

fn checks(json: &str) -> Vec<Check> {
    compile(json).expect("compiles").combat
}

/// The `(kind, cmp, value)` atoms of a compiled filter.
fn atoms(f: &gx_prog::filter::Filter) -> Vec<(u8, u8, i16)> {
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .map(|a| (a.kind, a.cmp, a.value))
        .collect()
}

#[test]
fn the_source_itself_compiles_to_a_self_only_check() {
    let c = checks(&card(THIS, &blocked_by(SMALL)));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::CantBeBlockedBy);
    assert_eq!(c[0].scope, Scope::SelfOnly);
    assert_eq!(c[0].flags, 0);
    assert!(
        c[0].who.is_any(),
        "the scope already names the only attacker"
    );
    assert_eq!(atoms(&c[0].by), vec![(atom::POWER, cmp::LE, 2)]);
}

#[test]
fn a_set_you_control_compiles_to_the_yours_scope_with_who() {
    let c = checks(&card(YOUR_WALLS, &blocked_by(SMALL)));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::CantBeBlockedBy);
    assert_eq!(c[0].scope, Scope::YourCreatures);
    // `who` carries the set, the subtype atom numbering a program id.
    assert!(!c[0].who.is_any());
    let sub: Vec<(u8, u8)> = atoms(&c[0].who).into_iter().map(|a| (a.0, a.1)).collect();
    assert_eq!(sub.first(), Some(&(atom::SUBTYPE, cmp::EQ)));
    assert_eq!(atoms(&c[0].by), vec![(atom::POWER, cmp::LE, 2)]);
}

/// The object the source is attached to ("enchanted creature").
const ATTACHED: &str =
    r#"{"Objects": {"kind": "One", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}}"#;

#[test]
fn a_set_of_every_controller_compiles_to_all_creatures_with_who() {
    let c = checks(&card(EVERY_CREATURE, &blocked_by(SMALL)));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::CantBeBlockedBy);
    assert_eq!(c[0].scope, Scope::AllCreatures);
    assert!(!c[0].who.is_any(), "who carries the set");
    assert_eq!(atoms(&c[0].by), vec![(atom::POWER, cmp::LE, 2)]);
}

#[test]
fn the_attached_object_compiles_to_the_attached_scope() {
    let c = checks(&card(ATTACHED, &blocked_by(SMALL)));
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::CantBeBlockedBy);
    assert_eq!(c[0].scope, Scope::Attached);
    assert!(c[0].who.is_any(), "the scope names the only attacker");
    assert_eq!(atoms(&c[0].by), vec![(atom::POWER, cmp::LE, 2)]);
}

#[test]
fn a_set_naming_another_object_refuses() {
    // "Other creatures": `who` is tested with no source object.
    let others = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let s = StaticAbility {
        scope: IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: others,
        }),
        changes: vec![Change::Rule(Box::new(Rule::BlockedBy(Filter::Subtype(
            "Wall".into(),
        ))))],
        cond: None,
    };
    let r = gx_compile::statics::row(&s, &Subtypes::default(), &mut Vec::new());
    assert_eq!(r.err().as_deref(), Some("engine:blocked by scope"));
}

#[test]
fn a_condition_on_the_static_refuses() {
    let s = StaticAbility {
        scope: IrScope::This,
        changes: vec![Change::Rule(Box::new(Rule::BlockedBy(Filter::Subtype(
            "Wall".into(),
        ))))],
        cond: Some(StaticCond::Monarch),
    };
    let r = gx_compile::statics::row(&s, &Subtypes::default(), &mut Vec::new());
    assert_eq!(r.err().as_deref(), Some("engine:blocked by condition"));
}
