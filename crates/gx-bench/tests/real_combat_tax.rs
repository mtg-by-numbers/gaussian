//! A combat tax from real card text, served by the real-card program
//! (M1L-5a, CR 508.1g-508.1h, 509.1d): the pinned 004 enchantment whose one
//! static taxes attacking its controller's seat compiles to one
//! `AttackCost`/`AttackingYou` check, and the pinned 005 creature whose static
//! taxes the seat and the planeswalkers it controls compiles to
//! `AttackCost`/`AttackingYouOrYours`. `RealBook` serves both through
//! `Program::has_combat_checks` and `Program::combat_checks`, and a card
//! without a tax serves none. Prints counts only. Skips, saying so, when the
//! release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::spell::GENERIC;
use gx_view::ce::part::Program;

/// The pinned 004 enchantment: "{2} for each creature that attacks you".
const SEAT_TAX: &str = "e828b189-0e8f-43b8-b909-4c23e742e028";
/// The pinned 005 creature: "{1} for each creature that attacks you or a
/// planeswalker you control" (its "as long as untapped" condition is M1L-5b's).
const WALKER_TAX: &str = "69aa6809-5468-413a-94c9-562e6de93957";
/// A creature its controller may have assign its combat damage as though it weren't blocked.
const AS_UNBLOCKED: &str = "f77dfcb6-72b0-4d50-8177-6f6c57a034b9";
/// A spell that has creatures do so this turn.
const AS_UNBLOCKED_SPELL: &str = "c5866507-ef3b-446a-99ea-d31d974bdb01";
/// The pinned vanilla creature: no combat check.
const VANILLA: &str = "0056e07b-416b-487e-9e6c-3697db402dd4";

/// The lowered pool, or None (release absent).
fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_combat_tax: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(pinned_cards::lower_ids(&rel, ids))
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// A program of these cards, card ids 1 to n in order.
fn book(cards: &[&Lowered]) -> RealBook {
    RealBook::of(cards).expect("the compiled cards make a program")
}

/// The pips of a tax of `n` generic mana.
fn generic(n: u8) -> [u8; 8] {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

#[test]
fn the_real_book_serves_the_seat_tax() {
    let Some(pool) = pool(&[SEAT_TAX, VANILLA]) else {
        return;
    };
    let b = book(&[by_id(&pool, SEAT_TAX), by_id(&pool, VANILLA)]);
    assert!(b.has_combat_checks(), "a tax makes the program fact true");
    // CR 510.1c: the damage of a blocked attacker asks for its own kind of check only.
    assert!(!b.has_as_unblocked());
    let checks: &[Check] = b.combat_checks(1, 0);
    assert_eq!(
        checks,
        &[Check {
            kind: Kind::AttackCost,
            scope: Scope::AttackingYou,
            flags: 0,
            pips: generic(2),
            who: gx_prog::filter::Filter::ANY,
            by: gx_prog::filter::Filter::ANY,
            ..Check::NONE
        }]
    );
    // The vanilla creature carries none, and the fact is per program.
    assert!(b.combat_checks(2, 0).is_empty());
}

#[test]
fn the_real_book_serves_the_walker_tax() {
    let Some(pool) = pool(&[WALKER_TAX]) else {
        return;
    };
    let b = book(&[by_id(&pool, WALKER_TAX)]);
    assert!(b.has_combat_checks());
    let checks = b.combat_checks(1, 0);
    assert_eq!(checks.len(), 1, "{checks:?}");
    assert_eq!(checks[0].kind, Kind::AttackCost);
    assert_eq!(checks[0].scope, Scope::AttackingYouOrYours);
    assert_eq!(checks[0].pips, generic(1));
}

/// A program of cards with no tax serves nothing: the fact is not always true.
#[test]
fn a_program_without_a_tax_serves_no_check() {
    let Some(pool) = pool(&[VANILLA]) else {
        return;
    };
    let b = book(&[by_id(&pool, VANILLA)]);
    assert!(!b.has_combat_checks());
    assert!(b.combat_checks(1, 0).is_empty());
}

/// CR 510.1c, 609.4: a static of a permanent and the effect of a spell both say that blocked
/// attackers have the question.
#[test]
fn the_real_book_says_that_an_attacker_may_pass_its_blockers() {
    let Some(pool) = pool(&[AS_UNBLOCKED, AS_UNBLOCKED_SPELL]) else {
        return;
    };
    for id in [AS_UNBLOCKED, AS_UNBLOCKED_SPELL] {
        assert!(book(&[by_id(&pool, id)]).has_as_unblocked(), "{id}");
    }
}
