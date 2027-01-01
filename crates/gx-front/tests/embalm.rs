//! Embalm (CR 702.128a) and eternalize (CR 702.129a)
//! (`gx_front::lower::mech::kw3::embalm`): "[cost], exile this card from your
//! graveyard: create a token that's a copy of it, except ..." lowers to a
//! graveyard-scoped sorcery ability with a mana cost plus a self-exile cost
//! and a token copy of the source whose exceptions are white (embalm) or
//! black and 4/4 (eternalize), a Zombie, and no mana cost (CR 707.9b). A cost
//! with `{X}` or a non-mana part, or a filter or amount, refuses by name.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{Colour, ObjRef, ObjSet, PlayerRef};
use gx_front::ir::scoped::{ScopeZone, Scoped};
use gx_front::ir::tokens::{CopyExcept, CopyTokens};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::mech;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A node of mechanic `name` whose cost has the given parts.
fn node(name: &str, parts: &str) -> Value {
    json(&format!(
        r#"{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Mechanic","args":{{"amount":null,"cost":{{"parts":[{parts}]}},
            "filter":null,"mechanic":"{name}"}}}}}}}}"#
    ))
}

const COST: &str = r#"{"Mana":[{"Generic":2},{"Color":"White"}]}"#;

/// The lowered ability's cost parts, limits and copy effect.
fn shape(name: &str) -> (Vec<CostPart>, Limits, CopyTokens) {
    let a = mech::ability(&node(name, COST))
        .expect("a mechanic")
        .expect("lowers");
    let Ability::Scoped(scoped) = a else {
        panic!("expected Ability::Scoped, got {a:?}");
    };
    let Scoped {
        zone,
        cycling,
        reinforce,
        ability,
    } = *scoped;
    assert_eq!(zone, ScopeZone::Graveyard);
    assert!(!cycling && !reinforce);
    let Ability::Activated { cost, limits, body } = ability else {
        panic!("expected Ability::Activated");
    };
    assert!(body.targets.is_empty());
    let [Effect::CreateTokenCopies(k)] = body.effects.as_slice() else {
        panic!("expected one token copy, got {:?}", body.effects);
    };
    (cost.parts, limits, (**k).clone())
}

/// CR 702.128a, 707.9b: embalm makes one white Zombie token copy with no mana
/// cost and keeps the printed size.
#[test]
fn embalm_lowers_to_a_white_zombie_copy_from_the_graveyard() {
    let (parts, limits, k) = shape("Embalm");
    assert!(limits.sorcery);
    let [CostPart::Mana(m), CostPart::Move { set, count, to }] = parts.as_slice() else {
        panic!("expected mana + exile self, got {parts:?}");
    };
    assert_eq!(m.generic, 2);
    assert_eq!(*set, ObjSet::One(ObjRef::Source));
    assert_eq!(*count, 1);
    assert_eq!(*to, Destination::Exile);
    assert_eq!(
        k,
        CopyTokens {
            count: Num::Fixed(1),
            who: PlayerRef::You,
            of: ObjRef::Source,
            except: CopyExcept {
                set_colours: Some(vec![Colour::W]),
                add_subtypes: vec!["Zombie".to_owned()],
                no_mana_cost: true,
                embalmed: true,
                ..CopyExcept::default()
            },
            tapped: false,
        }
    );
}

/// CR 702.129a, 707.9b: eternalize is the same, black and 4/4.
#[test]
fn eternalize_lowers_to_a_black_four_four_zombie_copy() {
    let (parts, limits, k) = shape("Eternalize");
    assert!(limits.sorcery);
    assert_eq!(parts.len(), 2);
    assert_eq!(
        k.except,
        CopyExcept {
            set_colours: Some(vec![Colour::B]),
            add_subtypes: vec!["Zombie".to_owned()],
            set_pt: Some((4, 4)),
            no_mana_cost: true,
            ..CopyExcept::default()
        }
    );
    assert_eq!(k.of, ObjRef::Source);
}

/// A cost with a non-mana part or `{X}` refuses by the mechanic's name, and
/// both names are lowered mechanics.
#[test]
fn an_unreadable_cost_refuses_by_name() {
    for name in ["Embalm", "Eternalize"] {
        let r = mech::ability(&node(name, &format!(r#"{COST},{{"Tap":null}}"#))).expect("a mechanic");
        assert_eq!(r.err(), Some(format!("engine:mechanic {name}")));
        let r = mech::ability(&node(name, r#"{"Mana":["X",{"Color":"Black"}]}"#)).expect("a mechanic");
        assert_eq!(r.err(), Some(format!("engine:mechanic {name}")));
        assert!(
            mech::missing(&[format!("Mechanic::{name}")].into_iter().collect())
                .next()
                .is_none(),
            "{name} is a lowered mechanic"
        );
    }
}
