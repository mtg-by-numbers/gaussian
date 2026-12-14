//! The two cards `lower::misread` corrects (#5109): the pinned data still has
//! each misreading (else its entry can go), the corrected abilities lower, and
//! no other id is touched (CR 110.4a, 603.2c, 608.2k).

gx_alloc::install!();

use gx_front::lower::{self, misread};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet};

/// Whether `f` asks for one of the six permanent types.
fn asks_types(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) => v.iter().any(asks_types),
        Filter::AnyOf(v) => v.len() == 6 && v.contains(&Filter::Type(CardType::Battle)),
        _ => false,
    }
}

fn event_asks(e: &TriggerEvent) -> bool {
    match e {
        TriggerEvent::Batch(e) => event_asks(e),
        TriggerEvent::ZoneChange { objects, .. } => asks_types(objects),
        _ => false,
    }
}

#[test]
fn the_two_cards_are_corrected_and_lower() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("misread: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let (mut typed, mut returns) = (false, false);
    rel.faces(|f, _| {
        let Some(g) = misread::fix(f) else { return };
        assert!(misread::fix(&g).is_none(), "corrected once: {}", f.oracle_id);
        let card = lower::lower(f).expect("lowers");
        for a in &card.abilities {
            match a {
                Ability::Triggered { event, .. } => typed |= event_asks(event),
                Ability::Activated { body, .. } => {
                    returns |= body.effects.iter().any(|e| {
                        matches!(e, Effect::DelayedTrigger(d)
                            if d.hold == Some(ObjSet::One(ObjRef::Paid(1))))
                    });
                }
                _ => {}
            }
        }
    })
    .expect("faces");
    assert!(typed, "the trigger asks for a permanent type, or its entry can go");
    assert!(returns, "the sacrificed card is held, or its entry can go");
}
