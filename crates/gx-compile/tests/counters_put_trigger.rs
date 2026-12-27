//! A counters-put trigger's row (`TriggerEvent::CountersPut`, CR 603.2,
//! 122.1a) and its once-each-turn mark (CR 603.2h): the row keeps an inert
//! `On::Enter` carrier with the `counters` marker bits, the counter kind in
//! the row's `qualifier` (read by `gx-view::trig_index`), and no tally
//! condition. The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, cond, seat};

fn draw_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn row_of(event: TriggerEvent) -> Result<layout::TriggerRow, String> {
    layout::trigger_row(&event, &draw_one(), &Subtypes::default())
}

fn counters(counter: Counter) -> TriggerEvent {
    TriggerEvent::CountersPut {
        objects: Filter::SameObject(ObjRef::Source),
        counter: Some(counter),
        by: Some(PlayerSet::One(PlayerRef::You)),
    }
}

/// CR 603.2, 122.1a: the counters event compiles to the counters carrier
/// row, the source as its subject, and the "you" seat.
#[test]
fn a_counters_put_trigger_compiles_to_the_counters_row() {
    let row = row_of(counters(Counter::PlusOne)).expect("the trigger compiles");
    assert_eq!(row.on, On::Enter);
    assert_eq!(row.seat, seat::YOU);
    assert_eq!(row.this & layout::counters::THIS, layout::counters::THIS);
    assert_eq!(row.this & layout::counters::MINUS, 0);
    assert_eq!(row.this & layout::counters::ONCE, 0);
    assert_eq!(row.cond.kind, cond::NONE);
    assert!(!row.batch);
}

/// CR 603.2c: a row on a single counter differs from one on one or more by the
/// each mark alone, which the once-each-turn mark (CR 603.2h) can stand beside.
#[test]
fn a_trigger_on_each_counter_carries_the_each_mark() {
    use layout::counters::{EACH, ONCE};
    let each = || TriggerEvent::EachCounterPut {
        objects: Filter::SameObject(ObjRef::Source),
        counter: Counter::PlusOne,
        by: Some(PlayerSet::One(PlayerRef::You)),
    };
    let whole = row_of(counters(Counter::PlusOne)).expect("the trigger compiles");
    let row = row_of(each()).expect("the trigger compiles");
    assert_eq!(whole.this & EACH, 0);
    assert_eq!(
        (row.on, row.seat, row.this),
        (whole.on, whole.seat, whole.this | EACH)
    );
    let once = row_of(TriggerEvent::OnceEachTurn(Box::new(each()))).expect("compiles");
    assert_eq!(once.this, row.this | ONCE);
}

/// CR 122.1a: a -1/-1 counters event carries the other kind bit.
#[test]
fn minus_one_counters_carry_the_minus_mark() {
    let row = row_of(counters(Counter::MinusOne)).expect("the trigger compiles");
    assert_eq!(row.this & layout::counters::MINUS, layout::counters::MINUS);
}

/// CR 603.2h: a once-each-turn limit marks the row; it is not a tally
/// condition, because no per-seat tally counts counters.
#[test]
fn a_once_each_turn_limit_marks_the_row() {
    let row = row_of(TriggerEvent::NthEachTurn(
        Box::new(counters(Counter::PlusOne)),
        1,
    ))
    .expect("the trigger compiles");
    assert_eq!(row.this & layout::counters::ONCE, layout::counters::ONCE);
    assert_eq!(row.cond.kind, cond::NONE);
}

/// CR 603.2h: the limit is once, so a larger count refuses rather than fire
/// on the wrong event.
#[test]
fn a_second_counters_put_each_turn_refuses() {
    assert_eq!(
        row_of(TriggerEvent::NthEachTurn(
            Box::new(counters(Counter::PlusOne)),
            2,
        ))
        .err(),
        Some("engine:counters trigger limit".to_owned())
    );
}

fn last_removed(counter: Counter) -> TriggerEvent {
    TriggerEvent::LastCounterRemoved {
        objects: Filter::SameObject(ObjRef::Source),
        counter,
    }
}

/// CR 603.2, 122.1, 702.63a: the last-removal event compiles to the counters
/// carrier row with the last-removal mark, and no placement or minus mark.
#[test]
fn a_last_removal_trigger_carries_the_last_mark() {
    let row = row_of(last_removed(Counter::Time)).expect("the trigger compiles");
    assert_eq!(row.on, On::Enter);
    assert_eq!(row.this & layout::counters::THIS, layout::counters::THIS);
    assert_eq!(row.this & layout::counters::LAST, layout::counters::LAST);
    assert_eq!(row.this & layout::counters::MINUS, 0);
    assert_eq!(row.cond.kind, cond::NONE);
}

/// Only the time kind has a last-removal row; another kind refuses.
#[test]
fn a_last_removal_of_another_kind_refuses() {
    assert_eq!(
        row_of(last_removed(Counter::Lore)).err(),
        Some("engine:last counter kind".to_owned())
    );
}

fn removed(counter: Option<Counter>, by: Option<PlayerSet>, each: bool) -> TriggerEvent {
    TriggerEvent::CountersRemoved {
        objects: Filter::SameObject(ObjRef::Source),
        counter,
        by,
        each,
    }
}

/// The mode code a removal row's `this` byte carries (`counters::MODE`).
fn mode(this: u8) -> u8 {
    layout::counters::MODE
        .iter()
        .enumerate()
        .fold(0, |c, (i, b)| c | u8::from(this & b != 0) << i)
}

/// CR 122.6, 603.2c: "whenever you remove a time counter" is the removal
/// carrier, the "you" seat, and the mode of time counters each heard (2).
#[test]
fn a_removal_by_you_carries_its_mode_and_seat() {
    let you = Some(PlayerSet::One(PlayerRef::You));
    let row = row_of(removed(Some(Counter::Time), you, true)).expect("the trigger compiles");
    assert_eq!(row.on, On::Enter);
    assert_eq!(row.seat, seat::YOU);
    let both = layout::counters::THIS | layout::counters::LAST;
    assert_eq!(row.this & both, both);
    assert_eq!(mode(row.this), 2);
    // "One or more" of any kind, by anyone or no one, is the last mode (7).
    let row = row_of(removed(None, None, false)).expect("the trigger compiles");
    assert_eq!((row.seat, mode(row.this)), (seat::ANY, 7));
    let row = row_of(removed(Some(Counter::PlusOne), None, true)).expect("compiles");
    assert_eq!(mode(row.this), 4);
}

/// A kind with no mode, each counter of any kind, or a remover other than
/// "you" (a removal no player made would pass it) refuses.
#[test]
fn a_removal_the_row_cannot_carry_refuses() {
    let kind = Some("engine:counters removed kind".to_owned());
    assert_eq!(
        row_of(removed(Some(Counter::Lore), None, false)).err(),
        kind
    );
    assert_eq!(row_of(removed(None, None, true)).err(), kind);
    let opp = Some(PlayerSet::Opponents(PlayerRef::You));
    assert_eq!(
        row_of(removed(Some(Counter::Time), opp, false)).err(),
        Some("engine:counters removed by".to_owned())
    );
}

/// CR 113.6b, 702.62a: an exile-scoped trigger compiles only on a card with
/// suspend, whose presence gates the engine's listing of exile.
#[test]
fn an_exile_trigger_needs_suspend() {
    use gx_ir::ability::Ability;
    use gx_ir::scoped::{ScopeZone, Scoped};
    let scoped = Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Exile,
        cycling: false,
        ability: Ability::Triggered {
            event: removed(Some(Counter::Time), None, true),
            body: draw_one(),
        },
        reinforce: false,
    }));
    let mut card = gx_ir::card::Card {
        abilities: vec![scoped],
        ..Default::default()
    };
    assert_eq!(
        gx_compile::cycling::exile_ok(&card).err(),
        Some("engine:exile trigger without suspend".to_owned())
    );
    card.abilities
        .push(Ability::Keyword(gx_ir::keyword::Keyword::Suspend(
            2,
            Default::default(),
        )));
    assert_eq!(gx_compile::cycling::exile_ok(&card), Ok(()));
}

/// CR 603.2c, 122.6: counters of any kind, one or more on a batch of objects, and each counter of a
/// kind but +1/+1 and -1/-1 are `On::Counter` rows with no marks but the one that hears each.
#[test]
fn any_kind_and_a_batch_of_objects_are_counter_rows() {
    let put = |counter| TriggerEvent::CountersPut {
        objects: Filter::Any,
        counter,
        by: None,
    };
    let batch = |ev| TriggerEvent::Batch(Box::new(ev));
    let any = row_of(put(None)).expect("any kind compiles");
    assert_eq!((any.on, any.this), (On::Counter(On::ANY_COUNTER), 0));
    let all = row_of(batch(put(Some(Counter::PlusOne)))).expect("a batch compiles");
    assert_eq!(
        (all.on, all.this),
        (On::Counter(1), gx_prog::spell::this::BATCH)
    );
    let lore = TriggerEvent::EachCounterPut {
        objects: Filter::Any,
        counter: Counter::Lore,
        by: None,
    };
    let each = row_of(lore.clone()).expect("each lore counter compiles");
    assert!(matches!(each.on, On::Counter(k) if k != On::ANY_COUNTER));
    assert_eq!(each.this, 0x04, "`counters::EACH`");
    assert_eq!(
        row_of(batch(lore)).err(),
        Some("engine:batch counters trigger".to_owned())
    );
}
