// card-data: the pinned oracle-grammar release (skips, saying so, when absent)
//! Real split cards (CR 709): a lowered split card reaches the engine through
//! [`RealBook`]'s [`Program`] methods (D-M2), and the engine's face code sees it:
//!
//! - the program serves the card's layout, the combined face 0 (CR 709.4) and
//!   the left and right halves as faces 1 and 2, each on a row of its own;
//! - the legal casts of a card in hand list each castable half and never the
//!   combined face 0 (709.3);
//! - a cast half resolves into the graveyard, where the card has the combined
//!   mana value (709.4b);
//! - card and token ids of a program of one-faced cards do not move when an
//!   Adventure and a split card are added after them.

gx_alloc::install!();

mod real_faces_support;

use gx_bench::real::RealBook;
use gx_compile::layout::types;
use gx_core::control::Outcome;
use gx_core::legal::{class, class_of};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::emit::cast_as;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::ce::part::{Program, layout};
use gx_view::chars;
use gx_view::derive::Buffer;
use real_faces_support::{W, is_cast, is_cast_of, pool_from, release};

/// The lowered cards of `ids` and the five basics, `None` (saying so) without
/// the pinned release.
fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let rel = release("real_split")?;
    Some(pool_from(
        &lower::cached(&rel).expect("the release lowers"),
        ids,
    ))
}

/// An instant/instant split card.
const SPLIT: &str = "087018b6-6355-4534-9a35-9336b4b7fccc";
/// A creature with a sorcery Adventure.
const ADVENTURER: &str = "0f222f3d-f02b-42b9-aedf-fb7ed92d4889";
/// A one-faced card whose spell makes a token (a creature token row).
const TOKEN_MAKER: &str = "00173df7-a584-410c-af1d-ada9c791056a";

/// The program serves the layout, the combined face 0 and both halves (CR
/// 709.3, 709.4), each on its own row.
#[test]
fn the_program_serves_the_three_faces() {
    let Some(p) = pool(&[SPLIT]) else {
        return;
    };
    let refs: Vec<&Lowered> = p.iter().collect();
    let book = RealBook::of(&refs).expect("the cards enter the real program");
    assert_eq!(book.layout(1), layout::SPLIT);
    assert!(book.has_faces());
    let (whole, left, right) = (book.face(1, 0), book.face(1, 1), book.face(1, 2));
    let names = [whole.name, left.name, right.name];
    assert!(
        names[0] != names[1] && names[1] != names[2] && names[0] != names[2],
        "three faces, three name ids"
    );
    assert_eq!(
        u16::from(whole.mana_value),
        u16::from(left.mana_value) + u16::from(right.mana_value),
        "face 0 has the combined mana value (709.4b)"
    );
    assert!(left.mana_value > 0 && right.mana_value > 0);
    assert_ne!(whole.types & types::INSTANT, 0);
    assert!(
        book.spell(1, 1).is_some() && book.spell(1, 2).is_some(),
        "the halves are spells"
    );
    assert_eq!(
        book.face(1, 3).mana_value,
        whole.mana_value,
        "an unknown face is the card's own"
    );
    assert_eq!(
        book.name_count() as usize,
        book.len(),
        "name ids count cards"
    );
}

/// CR 709.3: a split card in hand lists a cast of each castable half, never
/// of the combined face; CR 709.4b: the half resolves into the graveyard,
/// where the card's mana value is the combined one.
#[test]
fn a_half_is_cast_and_the_card_has_the_combined_value_in_the_graveyard() {
    let Some(p) = pool(&[SPLIT, ADVENTURER]) else {
        return;
    };
    let refs: Vec<&Lowered> = p.iter().collect();
    let mut w = W::new(
        RealBook::of(&refs).expect("the cards enter the real program"),
        true,
    );
    for s in 0..4u8 {
        w.lands_of(s, 3..=7);
        w.place(s, 1, zone::hand(usize::from(s)));
        // A permanent for a half to target, if it needs one.
        w.place(s, 2, zone::battlefield(n4::N));
    }
    let slots: Vec<u16> = (0..4).map(|s| w.slot_of(1, s)).collect();
    let o = w.step();
    let (d, _) = w.until_listed(o, |x| slots.iter().any(|&s| is_cast_of(x, s)));
    let (l, n) = w.list(&d);
    let slot = *slots
        .iter()
        .find(|&&s| l[..n].iter().any(|&x| is_cast_of(x, s)))
        .expect("a cast of a hand card");
    assert!(
        l[..n].iter().any(|&x| is_cast(x, slot, 1, cast_as::HALF))
            && l[..n].iter().any(|&x| is_cast(x, slot, 2, cast_as::HALF)),
        "each half is a cast option"
    );
    assert!(
        !l[..n].iter().any(|&x| class_of(x) == class::CAST
            && gx_core::control::cast::split(gx_core::legal::arg_of(x)) == (slot, 0, 0)),
        "the combined face is never cast (709.3)"
    );
    let at = l[..n]
        .iter()
        .position(|&x| is_cast(x, slot, 1, cast_as::HALF))
        .expect("listed") as u16;
    let o = w.apply(&d, at);
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone == zone::stack(n4::N)
    });
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone
            == zone::graveyard(usize::from(w.g.slots[usize::from(slot)].owner()))
    });
    assert!(matches!(o, Outcome::Decision(_)));
    chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x).unwrap();
    let e = chars::get(&w.d.view(), usize::from(slot)).expect("live slot");
    let whole = w.book.face(1, 0);
    assert_eq!(
        e.mana_value, whole.mana_value,
        "the combined value (709.4b)"
    );
    assert!(
        u16::from(e.mana_value) > u16::from(w.book.face(1, 1).mana_value),
        "more than the half cast"
    );
}

/// Card ids are the input order, token rows follow the cards and the back
/// rows (one for an Adventure, two for a split card) follow the tokens, so
/// adding those cards after one-faced ones moves no card and no token.
#[test]
fn card_and_token_ids_do_not_move() {
    let Some(p) = pool(&[SPLIT, ADVENTURER, TOKEN_MAKER]) else {
        return;
    };
    let dir = ogram::default_dir().expect("the release is present");
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let _ = lower::cached(&rel).expect("the release lowers");
    // One-faced: the token maker and the five basics (card ids 1 to 6).
    let mut one: Vec<&Lowered> = vec![&p[2]];
    one.extend(p[3..].iter());
    let plain = RealBook::of(&one).expect("one-faced cards enter");
    let mut more = one.clone();
    more.extend(p[..2].iter());
    let book = RealBook::of(&more).expect("an Adventure and a split card enter");
    assert_eq!(
        (plain.len(), book.len()),
        (6, 8),
        "back faces are not cards"
    );
    for card in 1..=6u16 {
        assert_eq!(plain.face(card, 0), book.face(card, 0), "card {card}");
    }
    // The token rows are the first past the cards, in both programs.
    let tokens = (7..).take_while(|&k| plain.row(k).is_some()).count();
    assert!(tokens > 0, "the token maker's token rows exist");
    for k in 1..=tokens as u16 {
        let (a, b) = (plain.row(6 + k), book.row(8 + k));
        assert_eq!(
            a.map(|r| (r.types, r.mana_value)),
            b.map(|r| (r.types, r.mana_value))
        );
    }
    assert!(
        plain.row(7 + tokens as u16).is_none(),
        "no row after the tokens"
    );
    // The extra rows follow the tokens, in card order and face order: the split
    // card's two halves (card 7), then the Adventure's inset (card 8).
    // (The added cards may make tokens of their own: those rows follow the
    // first program's and precede the extra rows.)
    let total = (1..).take_while(|&k| book.row(k).is_some()).count() as u16;
    assert!(total >= 8 + tokens as u16 + 3);
    let first = total - 2;
    assert_eq!(book.layout(7), layout::SPLIT, "card ids follow the input");
    assert_eq!(book.layout(8), layout::ADVENTURE);
    for (row, card, face) in [(first, 7, 1), (first + 1, 7, 2), (first + 2, 8, 1)] {
        assert_eq!(
            book.row(row).map(|r| (r.types, r.mana_value, r.cost)),
            Some((
                book.face(card, face).types,
                book.face(card, face).mana_value,
                book.spell(card, face).unwrap().cost
            )),
            "row {row} is face {face} of card {card}"
        );
    }
    assert_eq!(book.name_count() as usize, book.len());
}
