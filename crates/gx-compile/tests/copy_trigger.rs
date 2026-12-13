//! A trigger on a spell copy put on the stack (CR 707.10, 603.2) compiles to the
//! `CopiesSpell` row with the copy's controller as its seat; the real faces
//! that use it compile.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_prog::spell::{On, seat};

#[test]
fn a_copy_event_is_the_copies_row_and_no_cast_row() {
    let c = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Copies {
                players: PlayerSet::One(PlayerRef::You),
                spells: Filter::Any,
            },
            body: Body {
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    gx_ir::value::Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let r = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(r.triggers.len(), 1);
    assert_eq!((r.triggers[0].on, r.triggers[0].seat), (On::CopiesSpell, seat::YOU));
}

#[test]
fn the_real_faces_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("copy_trigger: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for oid in [
        "696f554d-0485-48a5-9273-3f6fb7d16a5d",
        "e3d2df4d-8c79-4391-bc4e-69325958a5be",
        "8305d576-21d8-4ce7-8eda-a7cd9793aca5",
        "a145ff8c-5812-4bcb-bd16-9839dc25121d",
        "6b071146-2f83-4fda-a55a-46fcb74e6f28",
    ] {
        let l = ix.lower_one(oid).expect("lower_one").expect("lowers");
        let r = compile(&l.card, &Subtypes::default()).unwrap_or_else(|e| panic!("{oid}: {e}"));
        assert!(
            r.triggers.iter().any(|t| t.on == On::CopiesSpell),
            "{oid}: a copy row"
        );
    }
}
