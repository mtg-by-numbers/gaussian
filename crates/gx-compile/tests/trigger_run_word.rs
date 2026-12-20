//! A triggered ability's lone "any number of target" word, or its "up to N target" word
//! with N read from the game, as one place and a run word (#4344; CR 603.3d, 601.2c,
//! 115.1d): the trigger row names where its picks start (`Program::run_word`) and keeps
//! the ops that read N. A count an announced X bounds still refuses on a trigger.
//! Invented bodies only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect, Players, Target, TargetBase, TargetCount, TargetKind, TargetRead};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::value::Value;

/// "When this enters, untap <word> target lands": one place, then the run word's picks.
fn body(count: (bool, bool), read: Option<i32>) -> Body {
    Body {
        targets: vec![Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
            filter: Filter::Type(CardType::Land),
            players: Players::All,
        }],
        effects: vec![Effect::Untap(ObjSet::RunWord)],
        counts: vec![TargetCount {
            start: 0,
            places: 1,
            min_x: count.0,
            max_x: count.1,
        }],
        read: read.map(|n| TargetRead {
            start: 0,
            places: 1,
            max: Value::Fixed(n),
        }),
        ..Body::default()
    }
}

fn row(b: Body) -> Result<layout::TriggerRow, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: b,
        }],
        ..Card::default()
    };
    let mut row = layout::compile(&card, &Subtypes::default())?;
    Ok(row.triggers.remove(0))
}

/// CR 603.3d, 115.1d: an "any number" word's row names the run word's entry.
#[test]
fn a_trigger_row_names_its_run_word() {
    let t = row(body((false, false), None)).expect("compiles");
    assert_eq!((t.run_word, t.targets.len()), (2, 1));
    assert!(t.count_read.is_none());
    let plain = row(Body {
        effects: vec![Effect::Untap(ObjSet::One(ObjRef::Target(0)))],
        counts: vec![],
        ..body((false, false), None)
    })
    .expect("compiles");
    assert_eq!(plain.run_word, 0);
}

/// CR 601.2c, 603.3d: a read word keeps the ops that read its number, at the one place.
#[test]
fn a_trigger_read_word_keeps_its_count_ops() {
    let t = row(body((false, false), Some(3))).expect("compiles");
    assert_eq!(t.run_word, 2);
    let r = t.count_read.expect("the number is read");
    assert_eq!(r.start, 0);
    assert!(r.from < r.to);
}

/// CR 603.3d, 107.3: a trigger announces no X, so a count X bounds still refuses; a count
/// bounded neither way needs a run word to hold its picks.
#[test]
fn a_trigger_count_needs_no_x_and_a_run_word() {
    for x in [(true, true), (false, true)] {
        assert_eq!(
            row(body(x, None)).err().as_deref(),
            Some("engine:trigger target count X"),
            "{x:?}"
        );
    }
    let lone = Body {
        effects: vec![Effect::Untap(ObjSet::One(ObjRef::Target(0)))],
        ..body((false, false), None)
    };
    assert_eq!(row(lone).err().as_deref(), Some("compile:target count"));
}
