// card-data: none (builds its cards by hand)

//! The side tables of a program (`gx_prog::side`): a row is found by its key, two
//! rows of one key are refused, and a program with no such card has no flag set.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_bench::real::side::SideTable;
use gx_bench::real::side::permit::By;
use gx_front::ir::ability::{Ability, Limits, TriggerEvent};
use gx_front::ir::change::Change;
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::cost::Cost;
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_front::ir::keyword::Keyword;
use gx_front::ir::statics::{Scope, StaticAbility};
use gx_front::lower::Lowered;
use gx_prog::side::{self, Permit};
use gx_view::ce::part::Program;

const PERMIT: Permit = Permit {
    until: side::until::END_OF_TURN,
    cast_only: false,
    price: side::price::OWN,
    cond: gx_prog::spell::Cond::NONE,
    ..Permit::PLAIN
};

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
    let all = [side::PART, side::SHIELD_ROW, side::TRIGGER_OTHER, side::CAST_EXTRA, side::PICK_RULES, side::PERMIT, side::PLAYER_AURA, side::EXILE_OWN, side::LAST_ATTACKS, side::ZONE_SCOPE, side::WORN_KEPT, side::ACTS_ON, side::HAS_DEALT, side::DONE_THIS_TURN, side::COMBAT_HISTORY, side::WORDS];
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

/// CR 611.3a: a static over a graveyard sets the flag, one over the battlefield does not.
#[test]
fn a_static_whose_scope_names_a_zone_is_told() {
    let lord = |zone: Zone| {
        let creatures = ObjSet::Zone {
            zone,
            players: (zone == Zone::Graveyard).then_some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Type(CardType::Creature),
        };
        let given = StaticAbility {
            scope: Scope::Objects(creatures),
            changes: vec![Change::GrantKeyword(Keyword::Flying)],
            cond: None,
        };
        card(vec![CardType::Enchantment], vec![Ability::Static(given)])
    };
    let flagged = |cards: &[&Lowered]| {
        let book = RealBook::of(cards).expect("links");
        book.side_flags() & side::flag(side::ZONE_SCOPE) != 0
    };
    let (field, yard) = (lord(Zone::Battlefield), lord(Zone::Graveyard));
    assert!(!flagged(&[&field]));
    assert!(flagged(&[&field, &yard]));
}

/// A spell's routine id is its card row: what card 2 prints and what routine 2 makes
/// are two permissions, whichever of them there is.
#[test]
fn a_printed_permission_and_a_made_one_of_the_same_number_are_two_rows() {
    let plain = card(vec![CardType::Creature], vec![]);
    let book = |rows: &[By]| {
        let rows = rows.iter().map(|b| (*b, PERMIT)).collect();
        RealBook::of(&[&plain, &plain]).expect("links").with_permits(rows).expect("the rows")
    };
    let none = book(&[]);
    assert_eq!((none.side_flags(), none.permit_printed(2, 0, 0), none.permit_made(2, 0)), (0, None, None));
    let both = book(&[By::Printed(2, 0), By::Made(2, 0)]);
    assert_eq!(both.side_flags(), side::flag(side::PERMIT));
    assert_eq!((both.permit_printed(2, 0, 0), both.permit_made(2, 0)), (Some(0), Some(1)));
    assert!(both.permit(1).is_some() && both.permit(2).is_none());
    let printed = book(&[By::Printed(2, 0)]);
    assert_eq!((printed.permit_printed(2, 0, 0), printed.permit_made(2, 0)), (Some(0), None));
    let made = book(&[By::Made(2, 0)]);
    assert_eq!((made.permit_printed(2, 0, 0), made.permit_made(2, 0)), (None, Some(0)));
    assert_eq!((made.permit_made(2, 1), made.permit_made(1, 0)), (None, None));
}

/// A back face is a row of its own after the cards (CR 712.1), and is asked for by the
/// card and its face.
#[test]
fn a_back_faces_permission_is_found_by_the_card_and_the_face() {
    let plain = card(vec![CardType::Creature], vec![]);
    let mut modal = card(vec![CardType::Creature], vec![]);
    modal.layout = Layout::Modal;
    modal.faces = vec![Card { types: vec![CardType::Enchantment], ..Card::default() }];
    let rows = vec![(By::Printed(1, 0), PERMIT), (By::Printed(3, 0), PERMIT)];
    let book = RealBook::of(&[&modal, &plain]).expect("links").with_permits(rows).expect("the rows");
    assert_eq!((book.permit_printed(1, 0, 0), book.permit_printed(1, 1, 0)), (Some(0), Some(1)));
    assert_eq!((book.permit_printed(2, 0, 0), book.permit_printed(1, 1, 1)), (None, None));
}

#[test]
fn a_program_holds_as_many_permissions_as_an_index_names() {
    let plain = card(vec![CardType::Creature], vec![]);
    let book = |n: usize| {
        let rows = (0..n).map(|i| (By::Made((i >> 8) as u16, i as u8), PERMIT)).collect();
        RealBook::of(&[&plain]).expect("links").with_permits(rows).map(|b| b.permit_made(15, 255))
    };
    assert_eq!(book(side::PERMIT_ROWS), Ok(Some(4095)));
    assert_eq!(book(side::PERMIT_ROWS + 1), Err("4097 permissions, at most 4096".into()));
}
