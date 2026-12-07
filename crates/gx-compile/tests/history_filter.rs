//! The damage-history filter atom's compile (M1S-7; CR 120.2a, 510.2):
//! `Filter::DealtDamageToControllerBySource` is one residual atom
//! `DEALT_TO_CONTROLLER` (`EQ 1`, `NE 1` negated) that reads the context's
//! seat mask, and a routine holding it compiles. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile_x as compile};
use gx_compile::layout;
use gx_compile::routine::compile as routine;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{Candidate, FilterCx, atom, cmp, sig, test};

fn atom_of(f: &Filter) -> (u8, u8, i16) {
    let f = compile(f, Site::Other, &Subtypes::default()).expect("compiles");
    assert_eq!(f.atoms_n, 1);
    let a = f.atoms[0];
    (a.kind, a.cmp, a.value)
}

/// The atom is `DEALT_TO_CONTROLLER = 1`; negated it is `NE`.
#[test]
fn the_variant_is_one_membership_atom() {
    let f = Filter::DealtDamageToControllerBySource;
    assert_eq!(atom_of(&f), (atom::DEALT_TO_CONTROLLER, cmp::EQ, 1));
    let not = Filter::Not(Box::new(f));
    assert_eq!(atom_of(&not), (atom::DEALT_TO_CONTROLLER, cmp::NE, 1));
}

/// A compiled filter reads the mask and passes only the damaged seat's
/// permanents; a filter without the atom never asks for it.
#[test]
fn the_compiled_filter_tests_the_mask() {
    let f = compile(
        &Filter::AllOf(vec![
            Filter::Not(Box::new(Filter::Type(CardType::Land))),
            Filter::DealtDamageToControllerBySource,
            Filter::Compare(Prop::ManaValue, Cmp::Eq, Value::X),
        ]),
        Site::Other,
        &Subtypes::default(),
    )
    .expect("compiles");
    assert!(f.reads_mark() && f.reads_x());
    let cand = |seat: u32| Candidate {
        sig: 1u128 << (sig::CTL + seat),
        mana_value: 3,
        ..Candidate::default()
    };
    let cx = |mark| FilterCx {
        mark,
        x: 3,
        ..FilterCx::default()
    };
    assert!(test(&f, &cand(1), &cx(0b10)));
    assert!(!test(&f, &cand(1), &cx(0b01)));
    assert!(!test(&f, &cand(1), &cx(0)));
    let plain = compile(&Filter::Permanent, Site::Other, &Subtypes::default()).expect("compiles");
    assert!(!plain.reads_mark());
}

/// A routine that destroys the set compiles.
#[test]
fn a_destroy_over_the_filter_compiles() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Destroy(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::DealtDamageToControllerBySource,
        })],
        ..Default::default()
    };
    assert_eq!(routine(&body, &Subtypes::default()).err(), None);
}

/// A static's affected set is read with no seat mask: it refuses by name
/// rather than matching nothing.
#[test]
fn a_static_refuses_the_history_filter() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::DealtDamageToControllerBySource,
            }),
            changes: vec![Change::Pump {
                power: Amount::Fixed(1),
                toughness: Amount::Fixed(1),
            }],
            cond: None,
        })],
        ..Card::default()
    };
    let e = layout::compile(&card, &Subtypes::default()).err();
    assert_eq!(e.as_deref(), Some("engine:history filter in a static"));
}
