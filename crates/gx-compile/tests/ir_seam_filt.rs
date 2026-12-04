//! Seam SEAM-FILT-2 (D-FILT-3 (a)): `StaticCond::ControlsWhere`, a static's
//! gate over a filter (CR 611.3a, 109.4), is reachable and refused by name.
//! The filter lane that builds it replaces the refusal arm in
//! `gx_compile::statics` and this file with its own test.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// The refusal compiling an artifact with one static over the source making
/// "+1/+1" while `cond` holds; `None` when it compiles.
fn face(cond: Option<StaticCond>) -> Option<String> {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::Pump {
                power: Amount::Fixed(1),
                toughness: Amount::Fixed(1),
            }],
            cond,
        })],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).err()
}

/// "As long as you control two or more Wizards": the gate over a filter.
fn controls_where() -> StaticCond {
    StaticCond::ControlsWhere {
        filter: Box::new(Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Subtype("Wizard".to_owned()),
        ])),
        n: 2,
    }
}

/// CR 611.3a, 109.4: the gate compiles to its named refusal, exactly. A stub
/// arm that compiled the gate to no condition (an always-on static) would
/// return `None` here and fail.
#[test]
fn controls_where_refuses_by_name() {
    assert_eq!(
        face(Some(controls_where())),
        Some("engine:static controls where".to_owned())
    );
}

/// The same static with no gate compiles, so the refusal above is the gate's
/// and not the static's.
#[test]
fn ungated_static_compiles() {
    assert_eq!(face(None), None);
}
