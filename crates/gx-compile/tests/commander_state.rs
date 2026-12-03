//! `Filter::Commander` at compile (CR 903.3, 903.3d): the commander filter
//! becomes one residual atom on the commander marker, in a target spec and on
//! its own, with the negation flipping the comparison; a battlefield static
//! scope, whose walk cannot test atoms, still refuses it by name.
//!
//! The card and filter literals are invented samples, never card text.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::{layout, statics};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, cmp};

/// The residual atoms of a compiled filter, as `(kind, comparison, value)`.
fn atoms_of(f: &pf::Filter) -> Vec<(u8, u8, i16)> {
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .map(|a| (a.kind, a.cmp, a.value))
        .collect()
}

/// An invented sorcery whose one target, on the battlefield, is `filter`.
fn target_row(filter: Filter) -> layout::Row {
    let spell = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                players: Players::All,
                filter,
            }],
            effects: vec![Effect::Destroy(ObjSet::One(ObjRef::Target(0)))],
        })],
        ..Card::default()
    };
    layout::compile(&spell, &Subtypes::default()).expect("the invented target spec compiles")
}

/// CR 903.3: a commander target compiles to one atom on the commander marker,
/// and the test reads the candidate's commander bit.
#[test]
fn the_commander_filter_compiles_to_the_commander_atom() {
    let row = target_row(Filter::Commander);
    assert_eq!(row.targets.len(), 1);
    let f = &row.targets[0].filter;
    assert_eq!(atoms_of(f), [(atom::COMMANDER, cmp::EQ, 1)]);
    assert!(f.reads_commander());
    let mut c = Candidate::default();
    assert!(!pf::test(f, &c, &FilterCx::default()));
    c.commander = true;
    assert!(pf::test(f, &c, &FilterCx::default()));
}

/// The same leaf on its own, and its negation: one atom, the comparison flipped.
#[test]
fn the_commander_filter_alone_and_negated() {
    let st = Subtypes::default();
    let f = filter::compile(&Filter::Commander, Site::Other, &st).expect("compiles");
    assert_eq!(atoms_of(&f), [(atom::COMMANDER, cmp::EQ, 1)]);
    let n = filter::compile(&Filter::Not(Box::new(Filter::Commander)), Site::Other, &st)
        .expect("compiles");
    assert_eq!(atoms_of(&n), [(atom::COMMANDER, cmp::NE, 1)]);
}

/// The layer walk tests five things and no atom: a static scope over the
/// commander filter keeps refusing, by the atom's name.
#[test]
fn a_battlefield_static_scope_refuses_it_by_name() {
    let ab = StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Commander,
        }),
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: None,
    };
    assert_eq!(
        statics::row(&ab, &Subtypes::default()).err().as_deref(),
        Some("engine:static filter commander")
    );
}
