//! The two cards `lower::misread` once corrected (#5109): from g0.22.4 the pinned
//! data reads both right, so nothing is corrected, and the abilities lower
//! (CR 110.4a, 603.2c, 608.2k).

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
fn the_two_cards_read_right_and_lower() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("misread: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let (mut typed, mut returns) = (false, false);
    rel.faces(|f, _| {
        if ![misread::PERMANENT_CARDS, misread::THAT_CARD].contains(&f.oracle_id.as_str()) {
            return;
        }
        // From g0.22.4 the data reads both right; nothing is put back with the mutant off.
        assert!(misread::fix(f).is_none(), "the wrong engine is on for {}", f.oracle_id);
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
    assert!(typed, "the trigger asks for a permanent type");
    assert!(returns, "the sacrificed card is held");
}

/// CR 608.2c: "the other creature" is never the enchanted one. When the release
/// itself says so, this fails and `misread::corrected` goes.
#[test]
fn the_other_creature_is_not_the_one_that_dealt_the_damage() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("misread: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let mut seen = 0;
    rel.faces(|f, _| {
        if !misread::OTHER_CREATURE.contains(&f.oracle_id.as_str()) {
            return;
        }
        assert!(
            !format!("{:?}", f.card).contains("\"Not\""),
            "the data tells the other creature now: {}",
            f.oracle_id
        );
        let card = format!("{:?}", lower::lower(f).expect("lowers"));
        assert!(card.contains("Not(SameObject(AttachedToSource))"), "{card}");
        seen += 1;
    })
    .expect("faces");
    assert_eq!(seen, 2);
}

/// CR 603.2: a limit counts only where the text has the sentence. When the release no longer sets it, this fails and
/// the correction goes.
#[test]
fn a_trigger_without_the_sentence_triggers_again() {
    let Some(dir) = gx_front::ogram::default_dir() else {
        println!("misread: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let rel = gx_front::ogram::Release::open(&dir).expect("pinned release");
    let mut seen = 0;
    rel.faces(|f, _| {
        if f.oracle_id != misread::NO_LIMIT || f.face_index != 0 {
            return;
        }
        let data = format!("{:?}", f.card);
        assert!(data.contains("(\"total\", Int(1))"), "the data has no limit now");
        let card = format!("{:?}", lower::lower(f).expect("lowers"));
        assert!(!card.contains("OnceEver"), "{card}");
        seen += 1;
    })
    .expect("faces");
    assert_eq!(seen, 1);
}
