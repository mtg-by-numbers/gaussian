// card-data: the pinned oracle-grammar release (skips, saying so, when absent)
//! Real split cards with fuse and aftermath (CR 702.102, 702.127), played
//! through [`RealBook`]'s [`Program`] methods (D-M2):
//!
//! - the program serves each card's `split` flags and whether any card has
//!   an aftermath half;
//! - an aftermath card's second half is not castable from a hand, is castable
//!   from its owner's graveyard, and is exiled as it resolves (702.127a);
//! - a fuse card in hand lists the fused cast beside its halves, which
//!   resolves both halves' instructions (702.102a, 702.102d).

gx_alloc::install!();

mod real_faces_support;

use gx_bench::real::RealBook;
use gx_core::legal::{arg_of, class, class_of};
use gx_front::ir::card::Layout;
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::emit::cast_as;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::ce::part::{Program, layout, split};
use gx_view::chars;
use gx_view::derive::Buffer;
use real_faces_support::{W, is_cast, is_cast_of, pool_from, release};

/// The lowered cards of `ids` and the five basics, `None` (saying so) without
/// the pinned release.
fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let rel = release("real_split_mechs")?;
    Some(pool_from(
        &lower::cached(&rel).expect("the release lowers"),
        ids,
    ))
}

/// A split card with aftermath: a sorcery half, then an aftermath half that
/// pumps a creature and gives it haste.
const AFTERMATH: &str = "16da9e4b-c6ee-4e70-8653-31ca147f3b01";
/// A split card with fuse: one half pumps a creature (+2/+4), the other
/// shrinks it (-6/-0).
const FUSE: &str = "2e0cd5a5-3aee-4b32-873a-e5a40bfba3e9";
/// A creature, the target of both cards.
const CREATURE: &str = "0f222f3d-f02b-42b9-aedf-fb7ed92d4889";

/// The Oracle id of the first plain creature of mana value at most 2 that
/// compiles alone: the aftermath card's first half returns one from a graveyard.
fn cheap_creature() -> Option<String> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    all.iter()
        .filter(|l| l.layout == Layout::Normal && l.card.types == [CardType::Creature])
        .filter(|l| {
            l.card.cost.as_ref().is_some_and(|c| {
                u32::from(c.generic) + c.pips.iter().map(|&p| u32::from(p)).sum::<u32>() <= 2
            })
        })
        .find(|l| RealBook::of(&[*l]).is_ok())
        .map(|l| l.oracle_id.clone())
}

/// The cards as ids 1 (aftermath), 2 (fuse), 3 (creature), 4 (a cheap
/// creature) and 5 to 9 (basics).
fn book() -> Option<RealBook> {
    let cheap = cheap_creature()?;
    let p = pool(&[AFTERMATH, FUSE, CREATURE, &cheap])?;
    let refs: Vec<&Lowered> = p.iter().collect();
    Some(RealBook::of(&refs).expect("the cards enter the real program"))
}

/// Every seat has lands and one copy of `card` in `to`; seat 0 has a creature.
fn world(card: u16, to: fn(usize) -> u8) -> Option<(W, Vec<u16>, u16)> {
    let mut w = W::new(book()?, true);
    for s in 0..4u8 {
        w.lands_of(s, 5..=9);
        w.place(s, card, to(usize::from(s)));
        // A creature of value 2 or less in a graveyard, for the first half.
        w.place(s, 4, zone::graveyard(usize::from(s)));
    }
    w.place(0, 3, zone::battlefield(n4::N));
    let slots = (0..4).map(|s| w.slot_of(card, s)).collect();
    let creature = w.slot_of(3, 0);
    Some((w, slots, creature))
}

fn size(w: &mut W, slot: u16) -> (i16, i16) {
    chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x).unwrap();
    let v = w.d.view();
    let at = usize::from(slot);
    (
        chars::power(&v, at).expect("a creature"),
        chars::toughness(&v, at).expect("a creature"),
    )
}

/// The program serves each split card's flags (CR 702.102a, 702.127a).
#[test]
fn the_program_serves_the_split_flags() {
    let Some(b) = book() else { return };
    assert_eq!(b.layout(1), layout::SPLIT);
    assert_eq!(b.layout(2), layout::SPLIT);
    assert_eq!(b.split_flags(1), split::AFTERMATH);
    assert_eq!(b.split_flags(2), split::FUSE);
    assert_eq!(b.split_flags(3), 0, "a creature has none");
    assert!(b.has_aftermath());
}

/// The aftermath flag is the aftermath bit of some card's `split` byte, not
/// "some card is split": a program with the fuse card and no aftermath card
/// answers no.
#[test]
fn a_program_without_an_aftermath_card_says_so() {
    let Some(p) = pool(&[FUSE, CREATURE]) else {
        return;
    };
    let refs: Vec<&Lowered> = p.iter().collect();
    let b = RealBook::of(&refs).expect("the cards enter the real program");
    assert_eq!(b.split_flags(1), split::FUSE);
    assert!(!b.has_aftermath(), "fuse alone is no aftermath");
}

/// CR 702.127a: from a hand only the first half; from the graveyard only the
/// aftermath half, and it is exiled as it resolves.
#[test]
fn an_aftermath_half_is_cast_from_the_graveyard_and_exiled() {
    let Some((mut w, slots, _)) = world(1, zone::hand) else {
        return;
    };
    let o = w.step();
    let (d, _) = w.until_listed(o, |x| slots.iter().any(|&s| is_cast_of(x, s)));
    let (l, n) = w.list(&d);
    for &s in &slots {
        assert!(
            !l[..n].iter().any(|&x| {
                class_of(x) == class::CAST
                    && matches!(gx_core::control::cast::split(arg_of(x)), (sl, 2 | 0, _) if sl == s)
            }),
            "neither the aftermath half nor the whole is cast from a hand"
        );
    }
    let Some((mut w, slots, creature)) = world(1, zone::graveyard) else {
        return;
    };
    let before = size(&mut w, creature);
    let o = w.step();
    let (d, i) = w.until_listed(o, |x| slots.iter().any(|&s| is_cast_of(x, s)));
    let (l, n) = w.list(&d);
    let slot = *slots
        .iter()
        .find(|&&s| is_cast_of(l[i as usize], s))
        .expect("a cast of a graveyard card");
    for &x in l[..n].iter().filter(|&&x| is_cast_of(x, slot)) {
        assert_eq!(
            gx_core::control::cast::split(arg_of(x)).1,
            2,
            "only the aftermath half is cast from a graveyard"
        );
    }
    let o = w.apply(&d, i);
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone == zone::exile(n4::N)
    });
    assert!(matches!(o, gx_core::control::Outcome::Decision(_)));
    assert_eq!(
        size(&mut w, creature),
        (before.0 + 2, before.1),
        "its effect happened (+2/+0)"
    );
}

/// CR 702.102a, 702.102d: the fused cast is listed from a hand and resolves
/// both halves: the creature gets +2/+4 and -6/-0.
#[test]
fn a_fused_cast_resolves_both_halves() {
    let Some((mut w, slots, creature)) = world(2, zone::hand) else {
        return;
    };
    let before = size(&mut w, creature);
    let o = w.step();
    let (d, i) = w.until_listed(o, |x| {
        slots.iter().any(|&s| is_cast(x, s, 0, cast_as::FUSED))
    });
    let (l, n) = w.list(&d);
    let slot = *slots
        .iter()
        .find(|&&s| is_cast(l[i as usize], s, 0, cast_as::FUSED))
        .expect("a fused cast");
    assert!(
        l[..n].iter().any(|&x| is_cast(x, slot, 1, cast_as::HALF))
            && l[..n].iter().any(|&x| is_cast(x, slot, 2, cast_as::HALF)),
        "the halves are listed beside it"
    );
    let o = w.apply(&d, i);
    let _ = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone
            == zone::graveyard(usize::from(w.g.slots[usize::from(slot)].owner()))
    });
    assert_eq!(
        size(&mut w, creature),
        (before.0 + 2 - 6, before.1 + 4),
        "both halves resolved (702.102d)"
    );
}
