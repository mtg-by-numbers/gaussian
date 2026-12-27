//! An "enters from a graveyard" trigger (CR 603.6a): an `On::Enter` row with
//! the `FROM_GRAVEYARD` mark; a move into a library stays refused. The cards
//! are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::spell::{On, this};

fn row_of(event: TriggerEvent) -> Result<layout::TriggerRow, String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    };
    layout::trigger_row(&event, &body, &Subtypes::default())
}

fn change(from: Option<Zone>, to: Zone) -> TriggerEvent {
    change_of(from, to, Filter::SameObject(ObjRef::Source))
}

fn change_of(from: Option<Zone>, to: Zone, objects: Filter) -> TriggerEvent {
    TriggerEvent::ZoneChange { from, to, objects }
}

/// CR 603.6a: a battlefield arrival from a graveyard is an enter row marked
/// with its source zone.
#[test]
fn enters_from_a_graveyard_is_a_marked_enter_row() {
    let row = row_of(change(Some(Zone::Graveyard), Zone::Battlefield)).expect("compiles");
    assert_eq!(row.on, On::Enter);
    assert_eq!(row.this & this::RELATION_MASK, this::SOURCE);
    assert_eq!(row.this & this::FROM_GRAVEYARD, this::FROM_GRAVEYARD);
}

/// CR 603.6a: an arrival from anywhere carries no mark.
#[test]
fn enters_from_anywhere_is_unmarked() {
    let row = row_of(change(None, Zone::Battlefield)).expect("compiles");
    assert_eq!(row.this & this::FROM_GRAVEYARD, 0);
}

/// A move into a library has no event: refused (owner decision, option C).
#[test]
fn a_move_into_a_library_stays_refused() {
    let err = row_of(change(Some(Zone::Graveyard), Zone::Library)).expect_err("refused");
    assert_eq!(err, "engine:zone change trigger to library");
}

/// CR 508.4: the engine writes the attack of a creature that enters attacking after its entry, so an
/// enter row that asks for an attacker is refused; one that asks as the creature dies is not.
#[test]
fn an_attacker_as_it_enters_is_refused() {
    let mine = || Filter::AllOf(vec![Filter::Attacking, Filter::Controller(Relation::You)]);
    for objects in [mine(), Filter::Attacking] {
        let err = row_of(change_of(None, Zone::Battlefield, objects)).expect_err("refused");
        assert_eq!(err, "engine:enters attacking, trigger");
    }
    let dies = change_of(Some(Zone::Battlefield), Zone::Graveyard, mine());
    assert_eq!(row_of(dies).expect("compiles").on, On::Die);
}
