// card-data: the pinned oracle-grammar release (skips, saying so, when absent)
//! Real Adventurer cards (CR 716): a lowered Adventure card reaches the engine
//! through [`RealBook`]'s [`Program`] methods (D-M2), and the engine's face code
//! sees it:
//!
//! - the legal casts of a card in hand list the card (face 0) and its
//!   Adventure (face 1, cast as an inset), CR 716.3;
//! - a resolved Adventure leaves its card in exile on an adventure (716.3d),
//!   from where only the card (face 0) may be cast, not the Adventure again;
//! - while cast as the Adventure the stack object has the Adventure's mana
//!   value (716.3b), and a land Adventurer on an adventure is played from
//!   exile (716.3d).

gx_alloc::install!();

mod real_faces_support;

use gx_bench::real::RealBook;
use gx_core::control::Outcome;
use gx_front::lower::{self, Lowered};
use gx_state::event::emit::cast_as;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::ce::part::{Program, layout};
use gx_view::chars;
use gx_view::derive::Buffer;
use real_faces_support::{W, is_cast, is_cast_of, is_play, pool_from, release};

/// The lowered cards of `ids` and the five basics, `None` (saying so) without
/// the pinned release.
fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let rel = release("real_adventure")?;
    Some(pool_from(
        &lower::cached(&rel).expect("the release lowers"),
        ids,
    ))
}

/// A creature with a sorcery Adventure.
const CREATURE: &str = "0f222f3d-f02b-42b9-aedf-fb7ed92d4889";
/// A land with a sorcery Adventure.
const LAND: &str = "4e34a49d-f031-48ac-a458-97b79124b76c";

/// The creature card, the land card and the five basic lands, as card ids 1, 2
/// and 3 to 7; the world has every seat's lands out and each seat's copy of
/// `card` in hand.
fn world(card: u16) -> Option<(W, Vec<u16>)> {
    let p = pool(&[CREATURE, LAND])?;
    let refs: Vec<&Lowered> = p.iter().collect();
    let book = RealBook::of(&refs).expect("the cards enter the real program");
    let mut w = W::new(book, true);
    for s in 0..4u8 {
        w.lands_of(s, 3..=7);
        w.place(s, card, zone::hand(usize::from(s)));
        // A permanent for the Adventure to target, if it needs one.
        w.place(s, 1, zone::battlefield(n4::N));
    }
    let slots = (0..4).map(|s| w.slot_of(card, s)).collect();
    Some((w, slots))
}

/// Casts the Adventure of whichever seat holds priority first, resolves it, and
/// returns the world at the next decision with that card's slot.
fn cast_inset(w: &mut W, slots: &[u16]) -> (Outcome, u16) {
    let o = w.step();
    let (d, i) = w.until_listed(o, |x| {
        slots.iter().any(|&s| is_cast(x, s, 1, cast_as::INSET))
    });
    let (l, _) = w.list(&d);
    let slot = *slots
        .iter()
        .find(|&&s| is_cast(l[i as usize], s, 1, cast_as::INSET))
        .expect("an inset cast");
    let o = w.apply(&d, i);
    (o, slot)
}

/// CR 716.3: a card in hand lists a cast as the creature and a cast as the
/// Adventure; CR 716.3b: on the stack it has the Adventure's mana value; CR
/// 716.3d: resolved, it is in exile on an adventure and only the creature is
/// cast from there.
#[test]
fn an_adventure_is_cast_resolves_into_exile_and_the_creature_follows() {
    let Some((mut w, slots)) = world(1) else {
        return;
    };
    let (adv, body) = (w.book.face(1, 1), w.book.face(1, 0));
    assert_eq!(w.book.layout(1), layout::ADVENTURE);
    assert_ne!(
        adv.mana_value, body.mana_value,
        "the halves cost differently"
    );
    let o = w.step();
    let (d, _) = w.until_listed(o, |x| {
        slots.iter().any(|&s| is_cast(x, s, 0, cast_as::NORMAL))
    });
    let (l, n) = w.list(&d);
    let slot = *slots
        .iter()
        .find(|&&s| l[..n].iter().any(|&x| is_cast(x, s, 0, cast_as::NORMAL)))
        .expect("the creature is cast from a hand");
    assert!(
        l[..n].iter().any(|&x| is_cast(x, slot, 1, cast_as::INSET)),
        "the Adventure is listed beside the creature (CR 716.3)"
    );
    let i = l[..n]
        .iter()
        .position(|&x| is_cast(x, slot, 1, cast_as::INSET))
        .expect("listed") as u16;
    let o = w.apply(&d, i);
    // On the stack: the Adventure's characteristics only (CR 716.3b).
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone == zone::stack(n4::N)
    });
    chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x).unwrap();
    let e = chars::get(&w.d.view(), usize::from(slot)).expect("live slot");
    assert_eq!(
        e.mana_value, adv.mana_value,
        "the Adventure's value (716.3b)"
    );
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone == zone::exile(n4::N)
    });
    assert_eq!(
        w.g.slots[usize::from(slot)].cast_as,
        cast_as::ON_ADVENTURE,
        "the card is on an adventure (716.3d)"
    );
    let (d, _) = w.until_listed(o, |x| is_cast(x, slot, 0, cast_as::NORMAL));
    let (l, n) = w.list(&d);
    assert!(
        !l[..n].iter().any(|&x| is_cast(x, slot, 1, cast_as::INSET)),
        "the Adventure is not cast again from exile (716.3d)"
    );
    assert!(l[..n].iter().any(|&x| is_cast_of(x, slot)));
}

/// CR 716.3d, 305.1: a land Adventurer on an adventure lists a land play from
/// exile.
#[test]
fn a_land_adventurer_on_an_adventure_is_played_from_exile() {
    let Some((mut w, slots)) = world(2) else {
        return;
    };
    assert_eq!(w.book.layout(2), layout::ADVENTURE);
    let (o, slot) = cast_inset(&mut w, &slots);
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone == zone::exile(n4::N)
    });
    assert_eq!(w.g.slots[usize::from(slot)].cast_as, cast_as::ON_ADVENTURE);
    let (d, _) = w.until_listed(o, |x| is_play(x, slot, 0));
    let (l, n) = w.list(&d);
    assert!(l[..n].iter().any(|&x| is_play(x, slot, 0)), "{d:?}");
}
