//! `act_sets::with_source_cost`: a cost that is its source's mana cost reads
//! the face it is given (CR 602.2b, 118.6, 107.3g, 709.4b, 712.6a, 719.2).

gx_alloc::install!();

use gx_prog::filter::Filter;
use gx_prog::spell::{Ability, Leg, Pips, Spell};
use gx_prog::spell_legs::MANA_COST_OF_SOURCE;
use gx_view::act_sets::{has_source_cost, with_source_cost};
use gx_view::ce::part::{Face, Program};

/// A split card: face 0 is the combined card, `{1}{U}{R}`, faces 1 and 2
/// its halves.
const SPLIT: u16 = 2;
/// `{X}{X}{G}`; its back face `{3}`.
const XCARD: u16 = 3;

struct Book;

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        let (cost, x): (Pips, u8) = match (card, face) {
            (SPLIT, 0) => ([0, 1, 0, 1, 0, 0, 0, 1], 0),
            (SPLIT, 1) => ([0, 1, 0, 0, 0, 0, 0, 0], 0),
            (SPLIT, 2) => ([0, 0, 0, 1, 0, 0, 0, 1], 0),
            (XCARD, 0) => ([0, 0, 0, 0, 1, 0, 0, 0], 2),
            (XCARD, 1) => ([0, 0, 0, 0, 0, 0, 0, 3], 0),
            _ => return None,
        };
        Some(Spell { cost, x, ..Spell::EMPTY })
    }
}

const LEGS: [Leg; 1] = [Leg { kind: MANA_COST_OF_SOURCE, n: 0, filter: Filter::ANY }];

fn granted(cost: Pips) -> Ability<'static> {
    Ability { cost, costs: &LEGS, ..Ability::default() }
}

#[test]
fn the_source_cost_is_added_to_the_abilitys_own() {
    let ab = granted([0, 0, 0, 0, 0, 0, 0, 1]);
    assert!(has_source_cost(&ab));
    // CR 709.4b: a split card's mana cost is its halves' together, face 0.
    assert_eq!(with_source_cost(&Book, Some((SPLIT, 0)), ab).cost, [0, 1, 0, 1, 0, 0, 0, 2]);
    // CR 107.3g: X is 0; CR 712.6a: the face given, the front.
    assert_eq!(with_source_cost(&Book, Some((XCARD, 0)), ab).cost, [0, 0, 0, 0, 1, 0, 0, 1]);
}

#[test]
fn no_face_or_no_leg_adds_nothing() {
    let ab = granted([0; 8]);
    // CR 708.2: a face-down object has no mana cost; the engine refuses it (CR 118.6).
    assert_eq!(with_source_cost(&Book, None, ab).cost, [0; 8]);
    let plain = Ability { cost: [0, 0, 0, 0, 0, 0, 0, 2], ..Ability::default() };
    assert!(!has_source_cost(&plain));
    assert_eq!(with_source_cost(&Book, Some((SPLIT, 0)), plain).cost, plain.cost);
}
