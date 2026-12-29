//! An ability's "up to N target ..." with N read from the game (CR 603.3d,
//! 601.2c): the routine starts with the ops that leave N in a register, the row
//! keeps where they end; a spell's row keeps them too.
//! Invented bodies only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect, Players, Target, TargetBase, TargetKind, TargetRead};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::value::Value;

fn body(read: Option<TargetRead>) -> Body {
    let up_to = |p| Target {
        kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), p),
        filter: Filter::Any,
        players: Players::All,
    };
    Body {
        targets: (0..4).map(up_to).collect(),
        effects: vec![Effect::Tap(ObjSet::One(ObjRef::Target(0)))],
        read,
        ..Default::default()
    }
}

fn read(max: Value) -> Option<TargetRead> {
    Some(TargetRead {
        start: 0,
        places: 4,
        max,
    })
}

/// CR 603.3d: the count is the source's times kicked; the first op leaves it in
/// the register the row names, and the routine's ops go on after them.
#[test]
fn a_read_count_is_a_prefix_of_the_trigger_routine() {
    let st = Subtypes::default();
    let ev = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::SameObject(ObjRef::Source),
    };
    let row = layout::trigger_row(&ev, &body(read(Value::Kicks)), &st).expect("compiles");
    let c = row.count_read.expect("the row keeps the count");
    assert_eq!((c.start, c.reg < 8), (0, true));
    assert!(c.from < c.to && usize::from(c.to) < row.ops.len());
    let none = layout::trigger_row(&ev, &body(None), &st).expect("compiles");
    assert_eq!(none.count_read, None);
}

/// CR 601.2c: a spell's row keeps where its count ops are, as a trigger's does.
#[test]
fn a_spell_with_a_read_count_keeps_it_in_its_row() {
    let card = |read| gx_ir::card::Card {
        lights: 0,
        stickers: None,
        types: vec![gx_ir::filter::CardType::Sorcery],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: None,
        pt: None,
        abilities: vec![gx_ir::ability::Ability::Spell(body(read))],
        paragraphs: Vec::new(),
    };
    let st = Subtypes::default();
    let row = layout::compile(&card(read(Value::Kicks)), &st).expect("compiles");
    let c = row.count_read.expect("the row keeps the count");
    assert!(c.from < c.to);
    let none = layout::compile(&card(None), &st).expect("compiles");
    assert_eq!(none.count_read, None);
}
