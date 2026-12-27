//! The side tables of a program (`gx_prog::side`): a row is found by its key, two
//! rows of one key are refused, and a program with no such card has no flag set.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_bench::real::side::SideTable;
use gx_front::ir::ability::{Ability, Limits, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::cost::Cost;
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_front::lower::Lowered;
use gx_prog::side;
use gx_view::ce::part::Program;

#[test]
fn a_row_is_found_by_its_key_and_two_rows_of_one_key_are_refused() {
    let (a, b, c) = (side::key(7, 1, 0), side::key(7, 0, 9), side::key(6, 255, 255));
    let t = SideTable::of(vec![(a, 'a'), (b, 'b'), (c, 'c')]).unwrap();
    assert_eq!([t.get(a), t.get(b), t.get(c)], [Some(&'a'), Some(&'b'), Some(&'c')]);
    assert_eq!(t.get(side::key(7, 0, 8)), None);
    let err = SideTable::of(vec![(a, 'a'), (b, 'b'), (a, 'c')]).err();
    assert_eq!(err.as_deref(), Some("two side table rows of key 0x00070100"));
}

#[test]
fn every_table_has_its_own_flag() {
    let all = [side::PART, side::SHIELD_ROW, side::TRIGGER_OTHER, side::CAST_EXTRA, side::PICK_RULES, side::PERMIT];
    let word = all.iter().fold(0, |w, t| w | side::flag(*t));
    assert_eq!(word.count_ones() as usize, all.len());
}

/// "Prevent all damage noncreature sources you don't control would deal to you this turn".
fn shield() -> Body {
    let sources = Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Type(CardType::Creature))),
        Filter::Controller(Relation::Opponent),
    ]);
    let players = PlayerSet::One(PlayerRef::You);
    Body {
        effects: vec![Effect::PreventToPlayers { players, sources, combat_only: false }],
        ..Body::default()
    }
}

fn card(types: Vec<CardType>, abilities: Vec<Ability>) -> Lowered {
    let pt = types.contains(&CardType::Creature).then_some((1, 1));
    Lowered { card: Card { types, pt, abilities, ..Card::default() }, ..Lowered::default() }
}

#[test]
fn a_made_filter_is_served_by_the_routine_that_makes_it() {
    let plain = card(vec![CardType::Creature], vec![]);
    let book = RealBook::of(&[&plain]).expect("links");
    assert_eq!(book.side_flags(), 0, "no card has a row");

    let entered = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Battlefield,
        objects: Filter::SameObject(ObjRef::Source),
    };
    let made = card(vec![CardType::Creature], vec![
        Ability::Activated { cost: Cost::default(), limits: Limits::default(), body: shield() },
        Ability::Triggered { event: entered, body: shield() },
    ]);
    let spell = card(vec![CardType::Instant], vec![Ability::Spell(shield())]);
    let book = RealBook::of(&[&plain, &made, &spell]).expect("links");
    assert_eq!(book.side_flags(), side::flag(side::SHIELD_ROW));
    let ability = book.ability(2, 0, 0).expect("the ability").effect.routine;
    let trigger = book.trigger(2, 0, 0).expect("the trigger").effect.routine;
    let cast = book.spell(3, 0).expect("the spell").routine;
    for r in [ability, trigger, cast] {
        assert!(book.repl_routine_at(r, 0).is_some(), "{r:#06x} makes the row");
        assert!(book.side_filter(side::SHIELD_ROW, side::key(r, 0, 0)).is_some(), "{r:#06x}");
        assert!(book.side_filter(side::SHIELD_ROW, side::key(r, 0, 1)).is_none());
        assert!(book.side_filter(side::PART, side::key(r, 0, 0)).is_none());
    }
}
