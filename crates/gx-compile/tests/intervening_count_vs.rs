//! An intervening "if" that sets the event player's count of a kind of
//! permanent against the controller's ("if that player controls more
//! creatures than you", CR 603.4, 603.2) compiles to the trigger row's
//! `cond::COUNT_VS_EVENT`: one filter with "you", read once for the event's
//! seat and once for the controller, and the comparison between the two
//! counts. Two sets of different kinds, or one with an excluded object,
//! still refuse `engine:intervening if Compare`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;
use gx_prog::spell::cond;

/// The battlefield permanents of `t` the seat `who` controls.
fn set(t: CardType, who: Relation) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![Filter::Type(t), Filter::Controller(who)]),
        ]),
    }))
}

/// "At the beginning of each opponent's end step, if `a` `op` `b`, you gain 1
/// life."
fn row_of(a: Value, op: Cmp, b: Value) -> Result<gx_prog::spell::Cond, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::End,
                players: PlayerSet::Opponents(PlayerRef::You),
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(Cond::Compare(a, op, b)),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| r.triggers[0].cond)
}

#[test]
fn that_player_with_more_is_a_count_versus_row() {
    let c = row_of(
        set(CardType::Creature, Relation::EventSubject),
        Cmp::Gt,
        set(CardType::Creature, Relation::You),
    )
    .expect("compiles");
    assert_eq!((c.kind, c.cmp), (cond::COUNT_VS_EVENT, cmp::GT));
}

#[test]
fn the_sides_swap_with_their_comparison() {
    let c = row_of(
        set(CardType::Land, Relation::You),
        Cmp::Lt,
        set(CardType::Land, Relation::EventSubject),
    )
    .expect("compiles");
    assert_eq!((c.kind, c.cmp), (cond::COUNT_VS_EVENT, cmp::GT));
}

#[test]
fn two_kinds_of_permanent_still_refuse() {
    assert_eq!(
        row_of(
            set(CardType::Land, Relation::EventSubject),
            Cmp::Gt,
            set(CardType::Creature, Relation::You),
        )
        .err(),
        Some("engine:intervening if Compare".to_owned())
    );
}
