//! An "enters from a graveyard" trigger (CR 603.6a): an `On::Enter` row with
//! the `FROM_ZONE` mark and the zone in its filter, as from exile or a hand; a move into a library stays refused. The cards
//! are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::spell::{On, this};
use gx_prog::static_cond::zone_bit;

fn row_of(event: TriggerEvent) -> Result<layout::TriggerRow, String> {
    row_if(event, None)
}

/// The row of `event` with the "if" `cond` that draws a card.
fn row_if(event: TriggerEvent, cond: Option<Cond>) -> Result<layout::TriggerRow, String> {
    let draw = Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let body = Body {
        targets: Vec::new(),
        effects: cond.map(Effect::Intervening).into_iter().chain([draw]).collect(),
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
fn enters_from_a_zone_is_a_marked_enter_row() {
    for (from, bit) in [
        (Zone::Graveyard, zone_bit::GRAVEYARD),
        (Zone::Exile, zone_bit::EXILE),
        (Zone::Hand, zone_bit::HAND),
    ] {
        let row = row_of(change(Some(from), Zone::Battlefield)).expect("compiles");
        assert_eq!(row.on, On::Enter);
        assert_eq!(row.this & this::RELATION_MASK, this::SOURCE);
        assert_eq!(row.this & this::FROM_ZONE, this::FROM_ZONE);
        assert!(row.filter.only_zone(bit), "{from:?}");
    }
}

/// CR 603.6a: an arrival from anywhere carries no mark.
#[test]
fn enters_from_anywhere_is_unmarked() {
    let row = row_of(change(None, Zone::Battlefield)).expect("compiles");
    assert_eq!(row.this & this::FROM_ZONE, 0);
    assert!(!row.filter.reads_zone());
}

/// A move into a library from a named zone stays refused; "from anywhere" compiles as `On::ToLibrary(ALL)`.
#[test]
fn a_move_into_a_library_stays_refused() {
    let err = row_of(change(Some(Zone::Graveyard), Zone::Library)).expect_err("refused");
    assert_eq!(err, "engine:zone change trigger to library");
    let into = change(None, Zone::Library);
    let own = Body {
        effects: vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Source),
            counter: Counter::PlusOne,
            count: Value::Fixed(1),
        }],
        ..Default::default()
    };
    let any = layout::trigger_row(&into, &own, &Subtypes::default()).expect("compiles");
    assert_eq!(any.on, On::ToLibrary(zone_bit::ALL));
    assert!(!any.on.looks_back());
    // CR 603.10a: a source that is put there with others is not heard, which shows unless it acts on itself alone.
    let err = row_of(into).expect_err("refused");
    assert_eq!(err, "engine:put into a library with its source (CR 603.10a)");
}

/// CR 508.4, 603.4: "when this enters from your hand, if it's attacking" compiles (entries from a hand
/// join combat before `On::Enter` triggers are matched); other source zones stay refused, and "if it's tapped"
/// compiles from any zone.
#[test]
fn attacking_as_it_enters_is_refused() {
    let asked = |from, f| {
        let cond = Cond::Is(ObjRef::Source, f);
        row_if(change(from, Zone::Battlefield), Some(cond))
    };
    assert!(asked(Some(Zone::Hand), Filter::Attacking).is_ok());
    assert_eq!(
        asked(None, Filter::Attacking).expect_err("refused"),
        "engine:attacking as it enters"
    );
    assert_eq!(
        asked(Some(Zone::Graveyard), Filter::Attacking).expect_err("refused"),
        "engine:attacking as it enters"
    );
    assert!(asked(Some(Zone::Hand), Filter::Tapped).is_ok());
}

/// CR 406.1, 603.10a: a row about a move into exile holds the zones the object may leave, and looks back when
/// one of them is the battlefield or a graveyard; "from anywhere" does not.
#[test]
fn a_move_into_exile_holds_the_zones_it_leaves() {
    use gx_prog::static_cond::zone_bit::{ALL, BATTLEFIELD, GRAVEYARD, LIBRARY};
    let into = |from, objects| {
        let to = Zone::Exile;
        row_of(TriggerEvent::ZoneChange { from, to, objects }).map(|r| r.on)
    };
    let either = Filter::AnyOf(vec![
        Filter::Zone(Zone::Graveyard),
        Filter::Zone(Zone::Library),
    ]);
    let card = Filter::Not(Box::new(Filter::Token));
    for (from, objects, zones, back) in [
        (Some(Zone::Battlefield), Filter::Any, BATTLEFIELD, true),
        (Some(Zone::Graveyard), Filter::Any, GRAVEYARD, true),
        (Some(Zone::Library), Filter::Any, LIBRARY, false),
        (None, either, GRAVEYARD | LIBRARY, true),
        (None, card, ALL, false),
    ] {
        let on = into(from, objects).expect("compiles");
        assert_eq!(on, On::ToExile(zones));
        assert_eq!(on.looks_back(), back, "{from:?}");
    }
    let err = into(Some(Zone::Exile), Filter::Any).expect_err("refused");
    assert_eq!(err, "engine:zone change trigger");
}

/// CR 603.10a: a move into a hand from a graveyard compiles as `On::ToHand(zone_bit::GRAVEYARD)`
/// and looks back in time; other non-battlefield moves into a hand stay refused.
#[test]
fn graveyard_to_hand_compiles_and_looks_back() {
    use gx_prog::static_cond::zone_bit::GRAVEYARD;
    let row = row_of(change(Some(Zone::Graveyard), Zone::Hand)).expect("compiles");
    assert_eq!(row.on, On::ToHand(GRAVEYARD));
    assert!(row.on.looks_back());
    assert_eq!(
        row_of(change(Some(Zone::Exile), Zone::Hand)).expect_err("refused"),
        "engine:zone change trigger"
    );
    assert_eq!(
        row_of(change(Some(Zone::Library), Zone::Hand)).expect_err("refused"),
        "engine:zone change trigger from library"
    );
    let cmd = row_of(change(Some(Zone::Battlefield), Zone::Command)).expect("compiles");
    assert_eq!(cmd.on, On::LeaveToCommand);
    assert!(cmd.on.looks_back());
}

/// CR 508.4: "enters attacking" is the attack row that follows the entry; the entry row cannot ask whether the
/// creature is not attacking, nor one from a named zone whether it is.
#[test]
fn enters_attacking_is_a_row_of_its_own() {
    let enters = |from, objects| {
        let to = Zone::Battlefield;
        row_of(TriggerEvent::ZoneChange { from, to, objects })
    };
    let mine = || Filter::AllOf(vec![Filter::Attacking, Filter::Controller(Relation::You)]);
    for objects in [mine(), Filter::Attacking] {
        let on = enters(None, objects).expect("compiles").on;
        assert_eq!(on, On::EntersAttacking);
        assert!(!on.looks_back());
    }
    let dies = change_of(Some(Zone::Battlefield), Zone::Graveyard, mine());
    assert_eq!(row_of(dies).expect("compiles").on, On::Die);
    for (from, objects) in [
        (Some(Zone::Hand), Filter::Attacking),
        (None, Filter::Not(Box::new(Filter::Attacking))),
    ] {
        let err = enters(from, objects).expect_err("refused");
        assert_eq!(err, "engine:attacking as it enters");
    }
}
