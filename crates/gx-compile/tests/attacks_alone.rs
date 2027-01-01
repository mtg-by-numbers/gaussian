//! Compiling "whenever a creature attacks alone" (`gx_compile::layout`,
//! `layout::atkwith`; CR 506.5, 603.2): the row is the plain attack row
//! (`On::Attacks`) with the trigger-time test [`cond::ATTACKS_ALONE`], so the
//! subject, filter and seat work as for a plain attack. An intervening "if"
//! beside it refuses: the row has one condition.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Alone, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;
use gx_prog::spell::{On, cond};

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Num::Fixed(2))
}

fn alone() -> TriggerEvent {
    TriggerEvent::AttacksAlone(Filter::SameObject(ObjRef::Source), Alone::Combat)
}

#[test]
fn attacks_alone_is_the_attack_row_with_the_alone_test() {
    let row = layout::trigger_row(&alone(), &body(vec![gain()]), &Subtypes::default())
        .expect("the trigger compiles");
    assert_eq!(row.on, On::Attacks);
    assert_eq!(row.cond.kind, cond::ATTACKS_ALONE);
}

#[test]
fn attacks_alone_with_an_intervening_if_asks_both() {
    let effects = vec![Effect::Intervening(Cond::Kicked), gain()];
    let row = layout::trigger_row(&alone(), &body(effects), &Subtypes::default())
        .expect("the trigger compiles");
    assert_eq!(row.cond.kind, cond::ALL_OF);
    assert_eq!(row.members[0].kind, cond::ATTACKS_ALONE);
    assert_eq!(row.members[1].kind, cond::KICKED);
}
