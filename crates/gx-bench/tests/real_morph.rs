// card-data: the pinned oracle-grammar release (skips, saying so, when absent)
//! A real morph creature, chosen from the pool by its shape, never by name
//! (CR 708.4, 702.37a, 702.37e), played through [`RealBook`]'s `Program`
//! methods (D-M2): the program serves its morph cost, the card is cast face
//! down for {3}, and once it is on the battlefield it turns face up for its
//! morph cost.

gx_alloc::install!();

mod real_faces_support;

use gx_bench::real::{RealBook, compile_row};
use gx_compile::filter::Subtypes;
use gx_core::control::land;
use gx_core::control::{Decision, DecisionKind, Outcome};
use gx_core::legal::{class, class_of, code};
use gx_front::ir::card::Layout;
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_state::event::emit::cast_as;
use gx_state::store::n4;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use real_faces_support::{W, is_cast, pool_from, release};

/// A plain morph creature: it compiles to a morph cost (not disguise) of at
/// most four mana and has no ability that needs a target.
fn pick(all: &[Lowered], want_disguise: bool) -> Option<(String, u8)> {
    let st = Subtypes::default();
    all.iter()
        .filter(|l| l.layout == Layout::Normal && l.card.types == [CardType::Creature])
        .find_map(|l| {
            let row = compile_row(l, &st).ok()?;
            let (pips, disguise) = row.mech.morph?;
            let total: u8 = pips.iter().sum();
            let plain = disguise == want_disguise
                && row.morph_legs.is_empty()
                && row.targets.is_empty()
                && (1..=4).contains(&total);
            (plain && RealBook::of(&[l]).is_ok()).then(|| (l.oracle_id.clone(), total))
        })
}

fn untapped(w: &W, seat: u8) -> usize {
    w.slots
        .iter()
        .filter(|&&(card, s, slot)| {
            let at = &w.g.slots[usize::from(slot)];
            s == seat
                && card >= 2
                && at.zone == zone::battlefield(n4::N)
                && at.status & status::TAPPED == 0
        })
        .count()
}

/// CR 708.4, 702.37e: the real morph card is cast face down for {3} and turned
/// up for its morph cost.
#[test]
fn a_real_morph_card_is_cast_face_down_and_turned_up() {
    let Some(rel) = release("real_morph") else {
        return;
    };
    let all = lower::cached(&rel).expect("the release lowers");
    let (id, morph_total) = pick(&all, false).expect("the pool has a plain morph creature");
    let pool = pool_from(&all, &[&id]);
    let refs: Vec<&Lowered> = pool.iter().collect();
    let book = RealBook::of(&refs).expect("the card enters the real program");
    assert!(book.has_face_down_cast(1), "served as castable face down");
    assert_eq!(
        book.morph_cost(1).map(|p| p.iter().sum::<u8>()),
        Some(morph_total)
    );
    assert!(!book.has_face_down_cast(2), "a basic land has none");

    let mut w = W::new(book, true);
    for s in 0..4u8 {
        w.lands_of(s, 2..=6);
        w.place(s, 1, zone::hand(usize::from(s)));
    }
    let copies: Vec<u16> = (0..4).map(|s| w.slot_of(1, s)).collect();
    let o = w.step();
    let (d, i) = listed(&mut w, o, |x| {
        copies.iter().any(|&c| is_cast(x, c, 0, cast_as::FACE_DOWN))
    });
    let (l, _) = w.list(&d);
    let slot = *copies
        .iter()
        .find(|&&c| is_cast(l[i as usize], c, 0, cast_as::FACE_DOWN))
        .expect("a face-down cast is listed");
    let seat = u8::try_from(copies.iter().position(|&c| c == slot).unwrap()).unwrap();
    let before = untapped(&w, seat);
    let o = w.apply(&d, i);
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone == zone::battlefield(n4::N)
    });
    assert_eq!(
        w.g.slots[usize::from(slot)].status & status::FACE_DOWN,
        status::FACE_DOWN,
        "it entered face down"
    );
    assert_eq!(before - untapped(&w, seat), 3, "the cast cost {{3}}");

    let turn = code(
        class::SPECIAL,
        land::operand(slot, land::action::TURN_FACE_UP as u8),
    );
    let (d, i) = listed(&mut w, o, |x| x == turn);
    let free = untapped(&w, seat);
    let o = w.apply(&d, i);
    let _ = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].status & status::FACE_DOWN == 0
    });
    assert_eq!(
        free - untapped(&w, seat),
        usize::from(morph_total),
        "the turn-up cost its morph cost"
    );
}

/// CR 708.4, 702.168a, 702.168b: a real disguise card cast face down enters
/// with the disguise profile and has ward {2} on the battlefield until turned
/// face up.
#[test]
fn a_real_disguise_card_is_cast_face_down_with_ward() {
    let Some(rel) = release("real_morph") else {
        return;
    };
    let all = lower::cached(&rel).expect("the release lowers");
    let (id, _) = pick(&all, true).expect("the pool has a plain disguise creature");
    let pool = pool_from(&all, &[&id]);
    let refs: Vec<&Lowered> = pool.iter().collect();
    let book = RealBook::of(&refs).expect("the card enters the real program");
    assert!(book.has_face_down_cast(1), "served as castable face down");
    assert_eq!(
        book.face_down_profile(1),
        gx_view::ce::part::face_down::DISGUISE,
        "CR 702.168b: real disguise card serves the DISGUISE face-down profile"
    );
    assert_eq!(
        book.face_down_profile(2),
        gx_view::ce::part::face_down::PLAIN,
        "a basic land serves PLAIN"
    );

    let mut w = W::new(book, true);
    for s in 0..4u8 {
        w.lands_of(s, 2..=6);
        w.place(s, 1, zone::hand(usize::from(s)));
    }
    let copies: Vec<u16> = (0..4).map(|s| w.slot_of(1, s)).collect();
    let o = w.step();
    let (d, i) = listed(&mut w, o, |x| {
        copies.iter().any(|&c| is_cast(x, c, 0, cast_as::FACE_DOWN))
    });
    let (l, _) = w.list(&d);
    let slot = *copies
        .iter()
        .find(|&&c| is_cast(l[i as usize], c, 0, cast_as::FACE_DOWN))
        .expect("a face-down cast is listed");
    let o = w.apply(&d, i);
    let o = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].zone == zone::battlefield(n4::N)
    });
    assert_eq!(
        w.g.slots[usize::from(slot)].status & status::FACE_DOWN,
        status::FACE_DOWN,
        "it entered face down"
    );
    assert_eq!(
        w.g.slots[usize::from(slot)].down,
        gx_view::ce::part::face_down::DISGUISE,
        "CR 702.168b: slot keeps the DISGUISE profile"
    );
    w.with(|cx| {
        cx.pull(gx_view::derive::ViewId::Chars).unwrap();
        let entry = gx_view::chars::get(&gx_view::derive::Buffer::view(&*cx.d), usize::from(slot))
            .expect("face-down permanent has chars");
        assert!(
            gx_view::chars::has(&entry, gx_view::chars::kw::WARD),
            "CR 702.168b: disguised permanent must have ward {{2}}"
        );
    });
    // CR 701.58c: a disguised card does not get the cloak's mana-cost turn-up.
    let cloak_mana_turn = code(
        class::SPECIAL,
        land::operand(slot, land::action::TURN_FACE_UP_BY_MANA as u8),
    );
    let turn = code(
        class::SPECIAL,
        land::operand(slot, land::action::TURN_FACE_UP as u8),
    );
    let (d, i) = listed(&mut w, o, |x| x == turn);
    let (l, n) = w.list(&d);
    assert!(
        !l[..n].contains(&cloak_mana_turn),
        "CR 701.58c: disguised card must not offer the cloak mana-cost turn-up"
    );
    let o = w.apply(&d, i);
    let _ = w.pass_until(o, |w| {
        w.g.slots[usize::from(slot)].status & status::FACE_DOWN == 0
    });
    assert_eq!(w.g.slots[usize::from(slot)].down, 0, "profile cleared on turn-up");
}

/// Passes priority (answering anything else plainly) until an entry `want`
/// accepts is listed; returns that decision and the entry's index. Unlike
/// `W::until_listed` it never takes an unwanted action on the way.
fn listed(w: &mut W, mut o: Outcome, want: impl Fn(u32) -> bool) -> (Decision, u16) {
    for _ in 0..4000 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let (l, n) = w.list(&d);
        if d.kind == DecisionKind::Priority {
            if let Some(i) = l[..n].iter().position(|&x| want(x)) {
                return (d, i as u16);
            }
            let pass = l[..n].iter().position(|&x| class_of(x) == class::PASS);
            o = w.apply(&d, pass.unwrap_or(0) as u16);
        } else {
            let at = w.plain(&d);
            o = w.apply(&d, at);
        }
    }
    panic!("the entry was never listed");
}
