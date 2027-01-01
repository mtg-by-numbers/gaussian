//! A discard trigger compiles (#6647; CR 701.9a, 702.29c, 702.29d, 113.6b):
//! `TriggerEvent::Discarded` is an `On::Discard` row with the discarder's seat
//! relation and, for "cycle", the cycle mark; a row about its own card works
//! from its owner's graveyard.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::{cycling, layout, toggle};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, seat, this};

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1))],
        ..Default::default()
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn me() -> Filter {
    Filter::SameObject(ObjRef::Source)
}

fn discarded(players: PlayerSet, cards: Filter, cycled: bool) -> TriggerEvent {
    TriggerEvent::Discarded { players, cards, cycled, by_player: false }
}

fn row(ev: &TriggerEvent) -> Result<layout::TriggerRow, String> {
    layout::trigger_row(ev, &body(), &Subtypes::default())
}

/// CR 701.9a, 603.2: the row's event and the discarder's seat relation.
#[test]
fn the_row_hears_a_discard_of_its_seat_relation() {
    for (players, want) in [
        (you(), seat::YOU),
        (PlayerSet::Opponents(PlayerRef::You), seat::OPPONENT),
        (PlayerSet::All, seat::ANY),
    ] {
        let r = row(&discarded(players, Filter::Any, false)).expect("the row compiles");
        assert_eq!((r.on, r.seat), (On::Discard, want));
        assert_eq!(r.this & (this::CYCLE | this::RELATION_MASK), 0, "any card, cycled or not");
    }
    // A player the row's seat cannot name refuses.
    let target = PlayerSet::One(PlayerRef::Target(0));
    assert!(row(&discarded(target, Filter::Any, false)).is_err());
}

/// CR 702.29c, 702.29d: "cycle" carries the mark; "cycle or discard" does not.
#[test]
fn only_a_cycle_row_carries_the_cycle_mark() {
    let cycle = row(&discarded(you(), Filter::Any, true)).expect("the row compiles");
    assert_eq!(cycle.this & this::CYCLE, this::CYCLE);
    let plain = row(&discarded(you(), Filter::Any, false)).expect("the row compiles");
    assert_eq!(plain.this & this::CYCLE, 0);
    // The wrong compile drops the mark.
    let wrong = toggle::with(Some("cycle-row-hears-any-discard"), || {
        row(&discarded(you(), Filter::Any, true)).expect("the row compiles")
    });
    assert_eq!(wrong.this & this::CYCLE, 0);
    // The wrong compile of the seat hears every player.
    let wrong = toggle::with(Some("discard-row-any-seat"), || {
        row(&discarded(you(), Filter::Any, false)).expect("the row compiles")
    });
    assert_eq!(wrong.seat, seat::ANY);
}

/// CR 109.2: "this card" and "another card" are the row's relation to its source.
#[test]
fn this_card_and_another_card_are_the_rows_relation() {
    let own = row(&discarded(you(), me(), true)).expect("the row compiles");
    assert_eq!(own.this & this::RELATION_MASK, this::SOURCE);
    let other = row(&discarded(you(), Filter::Not(Box::new(me())), false)).expect("the row compiles");
    assert_eq!(other.this & this::RELATION_MASK, this::OTHER);
}

/// A test of the discarded card is the row's filter, in a single-seat (`You`) batch too, which
/// compiles with `this::BATCH` (CR 603.2, 603.2c), and a batch of every player triggers once, or once
/// for each player that discards; that of cycled cards and the seam's instruction variant each refuse
/// by name.
#[test]
fn a_card_filter_and_batches_compile_and_a_cycled_batch_and_the_instruction_variant_refuse() {
    let creature = Filter::Type(CardType::Creature);
    let one = row(&discarded(you(), creature.clone(), false)).expect("a card test compiles");
    assert!(!one.filter.is_any() && one.this & this::BATCH == 0);
    let many = TriggerEvent::Batch(Box::new(discarded(you(), creature, false)));
    let many = row(&many).expect("a card test of a batch compiles");
    assert_eq!((many.filter, many.this & this::BATCH), (one.filter, this::BATCH));
    let batch_you = TriggerEvent::Batch(Box::new(discarded(you(), Filter::Any, false)));
    let r = row(&batch_you).expect("single-seat discard batch compiles");
    assert_eq!((r.on, r.seat, r.this & this::BATCH), (On::Discard, seat::YOU, this::BATCH));
    let batch_all = TriggerEvent::Batch(Box::new(discarded(PlayerSet::All, Filter::Any, false)));
    let r = row(&batch_all).expect("one trigger for all players compiles");
    assert_eq!((r.seat, r.this), (seat::ANY, this::BATCH));
    let of_each = |cycled| {
        let (players, cards) = (PlayerSet::All, Filter::Any);
        let one = TriggerEvent::Discarded { players, cards, cycled, by_player: true };
        row(&TriggerEvent::Batch(Box::new(one)))
    };
    let r = of_each(false).expect("one trigger for each player compiles");
    assert_eq!((r.seat, r.this), (seat::ANY, this::BATCH | this::PER_PLAYER));
    assert_eq!(of_each(true).err().as_deref(), Some("engine:discard batch"));
    let seam = TriggerEvent::Discards(Box::new(gx_ir::discard::Discard::AnyNumber));
    assert_eq!(row(&seam).err().as_deref(), Some("engine:discard event"));
}

fn card(ev: TriggerEvent) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered { event: ev, body: body() }],
        ..Card::default()
    }
}

/// CR 702.29c, 113.6b: a trigger on its own card's discard is listed from the
/// graveyard the card is put in; a watcher's stays a battlefield row.
#[test]
fn a_row_about_its_own_card_works_from_the_graveyard() {
    let st = Subtypes::default();
    let zone = |ev| layout::compile(&card(ev), &st).expect("the card compiles").triggers[0].zone;
    assert_eq!(zone(discarded(you(), me(), true)), cycling::GRAVEYARD);
    assert_eq!(zone(discarded(you(), me(), false)), cycling::GRAVEYARD);
    let once = TriggerEvent::OnceEachTurn(Box::new(discarded(you(), me(), true)));
    assert_eq!(zone(once), cycling::GRAVEYARD);
    assert_eq!(zone(discarded(you(), Filter::Any, true)), 0);
    assert_eq!(zone(discarded(PlayerSet::All, Filter::Not(Box::new(me())), false)), 0);
    // The wrong compile leaves the row on the battlefield.
    let wrong = toggle::with(Some("own-discard-row-on-battlefield"), || {
        layout::compile(&card(discarded(you(), me(), true)), &st).expect("the card compiles").triggers[0].zone
    });
    assert_eq!(wrong, 0);
}
