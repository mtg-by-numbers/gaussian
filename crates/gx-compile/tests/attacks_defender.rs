//! Compiling the attack-event trigger (`gx_compile::layout::trigger_row`;
//! CR 508.3a, 603.2): "a creature attacks you" sets the row's defender bit,
//! "or a planeswalker you control" its walkers bit, the attacker filter is the
//! row's filter, and "its controller" — `PlayerRef::ActivePlayer` — is the
//! `ctx.active` seat (CR 102.1, 508.1a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, SeatDesignation};
use gx_ir::value::Value as Num;
use gx_prog::op::disassemble;
use gx_prog::spell::{On, seat, this};

/// "When this creature attacks you, ..." with body `effects`.
fn row(event: &TriggerEvent, effects: Vec<Effect>) -> layout::TriggerRow {
    let body = Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    };
    layout::trigger_row(event, &body, &Subtypes::default()).expect("the trigger compiles")
}

fn attack(walkers: bool) -> TriggerEvent {
    TriggerEvent::AttacksDefender {
        attackers: Filter::Type(CardType::Creature),
        walkers,
    }
}

/// CR 508.3a: the defender is the controller, so the row carries
/// `seat::DEFENDER`; the attacker's filter is the row's own.
#[test]
fn attacks_you_compiles_to_the_defender_bit() {
    let row = row(&attack(false), vec![Effect::GainLife(you(), Num::Fixed(1))]);
    assert_eq!(row.on, On::Attacks);
    assert_eq!(row.seat, seat::DEFENDER);
    assert_eq!(row.this, this::ANY);
    assert!(!row.filter.is_any(), "the creature filter survives");
    assert!(!row.batch);
}

/// CR 508.3a: the second wording also covers a planeswalker.
#[test]
fn attacks_you_or_a_planeswalker_compiles_with_walkers() {
    let row = row(&attack(true), vec![Effect::GainLife(you(), Num::Fixed(1))]);
    assert_eq!(row.seat, seat::DEFENDER | seat::WALKERS);
}

/// A plain "whenever a creature attacks" keeps the empty seat byte: the
/// defender test reads only the two new bits.
#[test]
fn a_plain_attack_row_carries_no_defender_bit() {
    let row = row(
        &TriggerEvent::Attacks(Filter::Type(CardType::Creature)),
        vec![Effect::GainLife(you(), Num::Fixed(1))],
    );
    assert_eq!(row.seat, seat::ANY);
}

/// CR 102.1, 508.1a: "its controller" on an attack trigger is the active seat.
#[test]
fn its_controller_compiles_to_the_active_seat() {
    let row = row(
        &attack(true),
        vec![Effect::LoseLife(
            PlayerSet::One(PlayerRef::ActivePlayer),
            Num::Fixed(1),
        )],
    );
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    assert_eq!(text, "LOSE_LIFE ctx.active, #1\nRET\nRET\n");
}

/// CR 508.3a, 608.2h: "its controller" on an attack trigger reads the
/// attacking creature's controller from the one-member event group at
/// resolution time (`this::GROUP`).
#[test]
fn its_controller_reads_event_group_at_resolution() {
    let row = row(
        &attack(true),
        vec![Effect::LoseLife(
            PlayerSet::One(PlayerRef::ControllerOf(ObjRef::EventSubject)),
            Num::Fixed(1),
        )],
    );
    assert_ne!(row.this & this::GROUP, 0, "event group flag is set");
    let mut text = String::new();
    disassemble(&row.ops, &mut text).expect("the routine disassembles");
    assert!(
        text.contains("FOR_EACH_OBJ") && text.contains("GET") && text.contains("LOSE_LIFE"),
        "expected event-group controller read, got:\n{text}"
    );
}

/// The one player the engine reads as "you" in a body.
fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

/// CR 603.2, 508.3a, 603.2c: a batch of attackers at a defender is one
/// declaration by one player, so a body reading "that player" compiles: the
/// engine names the attacker's controller as the batch's subject. The monarch
/// test of the event (`OnEvent`, CR 726.2) is the row's own.
#[test]
fn a_batch_attack_row_reads_the_attacking_player() {
    use gx_ir::flow::Cond;
    let ev = TriggerEvent::Batch(Box::new(TriggerEvent::AttacksDefender {
        attackers: Filter::Any,
        walkers: false,
    }));
    let b = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Intervening(Cond::OnEvent(Box::new(Cond::Holds(
                SeatDesignation::Monarch,
                PlayerRef::You,
            )))),
            Effect::Draw(PlayerSet::One(PlayerRef::EventSubject), Num::Fixed(1)),
        ],
        ..Default::default()
    };
    let row = layout::trigger_row(&ev, &b, &Subtypes::default()).expect("the row compiles");
    assert_eq!(row.on, On::Attacks);
    assert_eq!(row.cond.kind, gx_prog::spell::cond::MONARCH);
    assert_ne!(row.this & this::BATCH, 0);
}
