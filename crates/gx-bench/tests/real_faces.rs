// card-data: the pinned oracle-grammar release (skips, saying so, when absent)
//! Real two-faced cards (CR 712): a lowered modal or transforming card's back
//! face reaches the engine through [`RealBook`]'s [`Program`] methods (D-M2),
//! and the engine's face code sees it:
//!
//! - a modal card whose back face is a land lists a land play of that face and
//!   it enters back face up with the back face's mana ability (CR 712.9, 712.8a);
//! - a modal card whose two faces are both spells lists a cast of either face
//!   (CR 712.8b). The only pool card of that shape does not compile yet (its
//!   front grants an ability), so the card is invented, built the way
//!   `gx_front::lower` delivers a modal card;
//! - the program serves each card's layout, its second face's characteristics
//!   (a colour indicator, CR 204.2, 712.6) and the Siege's front mana value
//!   (CR 712.6d, 310.12b);
//! - card and token ids of a program of one-faced cards do not move when
//!   two-faced cards are added after them (back-face rows follow the tokens).
//!
//! - a transforming card's own activated "transform this" ability, played
//!   through the real program, turns the permanent over: same object, back
//!   face up, the back's characteristics, the front's mana value, counters
//!   and damage kept (`a_transform_ability_turns_the_permanent_over`).
//!
//! The Siege's defeat (CR 310.12b: exiled when its last defense counter goes,
//! then cast transformed) is not driven here: `RealBook` serves no
//! `Program::siege_subtype` yet, so only the Program surface it needs is
//! asserted (`siege_surface_is_served`).

gx_alloc::install!();

mod real_faces_support;

use gx_bench::real::{self, RealBook};
use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome};
use gx_core::legal::{arg_of, class, class_of};
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::cost::ManaCost;
use gx_front::ir::filter::CardType;
use gx_front::ir::filter::Supertype;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{Event, EventKind as Kind};
use gx_state::store::ObjRef;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::ce::part::{Program, layout};
use gx_view::chars;
use gx_view::derive::Buffer;

/// A modal card: instant front, land back with a mana ability.
const MODAL_LAND: &str = "0bb73c07-0220-4ba9-8d85-3c357c223833";
/// A one-faced card whose spell makes a token (a creature token row).
const TOKEN_MAKER: &str = "00173df7-a584-410c-af1d-ada9c791056a";
/// A Siege: a battle front, a creature back with a colour indicator.
const SIEGE: &str = "2d125ef5-074c-44eb-a1d0-c308d48bfbc2";

/// A transforming card whose front has an activated "{5}{R}{R}: transform this".
/// The +1/+1 counter id (CR 122.1a).
const PLUS_ONE: u8 = 1;
const TRANSFORMER: &str = "0272ca81-e727-4f4b-b06e-072d70bb5558";

use real_faces_support::{W, is_play};

/// An invented modal card of two spell faces, a creature front and an
/// enchantment back, each costing one generic mana (CR 712.8b).
fn two_spells() -> Lowered {
    let face = |t: CardType, pt| Card {
        types: vec![t],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        pt,
        ..Card::default()
    };
    Lowered {
        card: face(CardType::Creature, Some((1, 1))),
        layout: Layout::Modal,
        faces: vec![face(CardType::Enchantment, None)],
        ..Lowered::default()
    }
}

/// The lowered cards under test, `None` (saying so) when the release is absent:
/// the modal land card, the invented two-spell card, the Siege and the five
/// basic lands (WUBRG), in that order, so they are card ids 1, 2, 3 and 4 to 8.
fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("real_faces: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let by_id = |id: &str| {
        all.iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} is in the release"))
            .clone()
    };
    let mut v = vec![by_id(MODAL_LAND), two_spells(), by_id(SIEGE)];
    for t in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let basic = all
            .iter()
            .find(|l| {
                l.card.supertypes.contains(&Supertype::Basic)
                    && l.card.subtypes.iter().any(|s| s == t)
                    && l.card.abilities.len() == 1
            })
            .unwrap_or_else(|| panic!("a basic land of subtype {t}"));
        v.push(basic.clone());
    }
    Some(v)
}

/// The program serves each two-faced card's layout and faces (CR 712.1, 712.6).
#[test]
fn the_program_serves_the_faces() {
    let Some(p) = pool() else { return };
    let refs: Vec<&Lowered> = p.iter().collect();
    let book = RealBook::of(&refs).expect("the cards enter the real program");
    assert!(book.features().faces, "a card has a second face");
    assert_eq!(book.layout(1), layout::MODAL);
    assert_eq!(book.layout(2), layout::MODAL);
    assert_eq!(book.layout(3), layout::TRANSFORMING);
    assert_eq!(book.layout(4), layout::NORMAL, "a basic land has one face");
    assert_ne!(
        book.face(1, 0).types,
        book.face(1, 1).types,
        "the faces differ"
    );
    assert_ne!(book.face(1, 1).types & types::LAND, 0, "the back is a land");
    assert_eq!(
        book.face(1, 5).types,
        book.face(1, 0).types,
        "an unknown face is the card's own"
    );
    assert!(
        !book.ability(1, 0, 0).is_some_and(|a| a.mana),
        "the front has no mana ability"
    );
    assert!(
        book.ability(1, 1, 0).is_some_and(|a| a.mana),
        "the back land has a mana ability (CR 305.6)"
    );
    assert!(book.spell(1, 0).is_some(), "the front is a spell");
    assert!(book.spell(1, 1).is_none(), "a land face is not cast");
    assert!(
        book.spell(2, 0).is_some() && book.spell(2, 1).is_some(),
        "both faces of the second modal card are spells"
    );
    assert_ne!(book.subtypes(2, 1), [1; 6], "subtypes resolve by face");
    assert_ne!(
        book.face(2, 0).name,
        book.face(2, 1).name,
        "faces have distinct name ids"
    );
    assert_eq!(
        book.name_count() as usize,
        book.len(),
        "name ids count cards"
    );
    assert_eq!(book.len(), 8, "back-face rows are not cards");
}

/// `Face::sorcery_timed` is the cast listing's timing test, face by face
/// (CR 307.5, 117.1a, 702.8a): a spell of sorcery timing whose face has no
/// printed flash, never a land face. A listing whose window is shut refuses
/// such a face before it reads the spell, so the two must agree.
#[test]
fn sorcery_timed_is_the_listing_timing_test() {
    let Some(p) = pool() else { return };
    let refs: Vec<&Lowered> = p.iter().collect();
    let book = RealBook::of(&refs).expect("the cards enter the real program");
    let mut timed = 0;
    for card in 1..=book.len() as u16 {
        for face in 0..2 {
            let f = book.face(card, face);
            let want = book
                .spell(card, face)
                .is_some_and(|s| s.timing == gx_prog::spell::Timing::Sorcery)
                && f.keywords & chars::kw::FLASH == 0;
            assert_eq!(f.sorcery_timed, want, "card {card} face {face}");
            timed += usize::from(want);
        }
    }
    assert!(timed > 0, "some face is sorcery-timed");
}

/// The Siege's surface: transforming layout, a red back creature face by its
/// colour indicator (CR 204.2, 712.6), the front's mana value for the cast
/// transformed permanent (CR 712.6d, 310.12b), and the commander identity
/// including the back face (CR 903.4).
#[test]
fn siege_surface_is_served() {
    let Some(p) = pool() else { return };
    let refs: Vec<&Lowered> = p.iter().collect();
    let book = RealBook::of(&refs).expect("the cards enter the real program");
    assert_eq!(p[2].layout, Layout::Transforming);
    assert_eq!(book.layout(3), layout::TRANSFORMING);
    let (front, back) = (book.face(3, 0), book.face(3, 1));
    assert_ne!(front.types & types::BATTLE, 0, "the front is a battle");
    assert_ne!(back.types & types::CREATURE, 0, "the back is a creature");
    assert_eq!(back.colours, 1 << 3, "the back's indicator makes it red");
    assert!(front.mana_value > 0, "the front carries the mana value");
    assert_eq!(back.mana_value, 0, "the back has no cost of its own");
    assert!(
        book.identity(3) & (1 << 3) != 0,
        "the identity counts the back face"
    );
    // CR 310.12: the protector and the defeat trigger key off the Siege
    // subtype, which the program now names.
    let siege = book.siege_subtype();
    assert_ne!(siege, 0, "a program with a battle names the Siege subtype");
    assert!(book.subtypes(3, 0).contains(&siege), "the front is a Siege");
}

/// CR 712.9, 712.8a: a modal card with a land back face lists a land play of
/// that face; played, it is on the battlefield back face up with the back
/// face's mana ability.
#[test]
fn a_modal_land_back_face_is_played() {
    let Some(p) = pool() else { return };
    let refs: Vec<&Lowered> = p.iter().collect();
    let mut w = W::new(
        RealBook::of(&refs).expect("the cards enter the real program"),
        false,
    );
    for s in 0..4u8 {
        w.place(s, 1, zone::hand(usize::from(s)));
    }
    let slots: Vec<u16> = (0..4).map(|s| w.slot_of(1, s)).collect();
    let o = w.step();
    let (d, i) = w.until_listed(o, |x| slots.iter().any(|&s| is_play(x, s, 1)));
    let (l, n) = w.list(&d);
    let slot = *slots
        .iter()
        .find(|&&s| is_play(l[i as usize], s, 1))
        .expect("a back-face play");
    assert!(
        !l[..n].iter().any(|&x| is_play(x, slot, 0)),
        "the front is not a land, so only the back is offered"
    );
    let o = w.apply(&d, i);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    assert_eq!(
        w.g.slots[usize::from(slot)].face,
        1,
        "it entered back face up"
    );
    assert_eq!(
        w.g.slots[usize::from(slot)].zone,
        zone::battlefield(n4::N),
        "it is on the battlefield"
    );
    // A back-face land that enters tapped (CR 614.1d) is an entry of that face.
    let entered_tapped = w.book.entry(1, 1).flags != 0;
    let (l, n) = w.list(&d);
    let mana = l[..n].iter().any(|&x| {
        class_of(x) == class::MANA && gx_core::control::activate::split(arg_of(x)).0 == slot
    });
    let tapped = w.g.slots[usize::from(slot)].status & zone::status::TAPPED != 0;
    assert_eq!(tapped, entered_tapped, "it enters as its back face says");
    assert_eq!(
        mana, !tapped,
        "the back face's mana ability is offered while it is untapped (CR 605.3a)"
    );
}

/// CR 712.8b: a modal card with two spell faces lists a cast of each face
/// when both are castable.
#[test]
fn both_spell_faces_of_a_modal_card_are_cast_options() {
    let Some(p) = pool() else { return };
    let refs: Vec<&Lowered> = p.iter().collect();
    let mut w = W::new(
        RealBook::of(&refs).expect("the cards enter the real program"),
        true,
    );
    for s in 0..4u8 {
        w.lands(s);
        w.place(s, 2, zone::hand(usize::from(s)));
    }
    let slots: Vec<u16> = (0..4).map(|s| w.slot_of(2, s)).collect();
    let casts = |x: u32, face: u8| {
        class_of(x) == class::CAST
            && slots.iter().any(|&s| {
                let (sl, f, _) = gx_core::control::cast::split(arg_of(x));
                sl == s && f == face
            })
    };
    let o = w.step();
    let (d, _) = w.until_listed(o, |x| casts(x, 0));
    let (l, n) = w.list(&d);
    assert!(
        l[..n].iter().any(|&x| casts(x, 1)),
        "the back face is a cast option beside the front"
    );
}

/// A [`RealBook`] that doesn't say which routines it has, so that each id there is gets asked.
struct AnyId<'a>(&'a RealBook);

impl Program for AnyId<'_> {
    fn face(&self, card: u16, face: u8) -> gx_view::ce::part::Face {
        self.0.face(card, face)
    }
    fn card_masks(&self) -> Option<gx_view::ce::part::CardMasks<'_>> {
        self.0.card_masks()
    }
    fn part(&self, routine: u16, part: u8) -> Option<gx_view::ce::part::Part> {
        self.0.part(routine, part)
    }
    fn permit(&self, id: u16) -> Option<&gx_prog::side::Permit> {
        self.0.permit(id)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        self.0.spell_by_routine(routine)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        self.0.ability_by_routine(routine)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Trigger<'_>> {
        self.0.trigger_by_routine(routine)
    }
}

/// A question about every routine of a program is asked of each id that it has a spell, an activated or a
/// triggered ability for, back faces and tokens among them, and of few others.
#[test]
fn a_program_is_asked_by_the_routines_it_has() {
    let Some(p) = pool() else { return };
    let two = RealBook::of(&p.iter().collect::<Vec<_>>()).expect("two-faced cards enter");
    let decks = real::load().ok();
    for book in std::iter::once(&two).chain(decks.as_ref().map(|r| &r.book)) {
        let mut asked = std::collections::BTreeSet::new();
        let end = book.some_routine(&mut |r| {
            asked.insert(r);
            false
        });
        assert!(!end);
        let serves = |r: &u16| {
            book.spell_by_routine(*r).is_some()
                || book.ability_by_routine(*r).is_some()
                || book.trigger_by_routine(*r).is_some()
        };
        let all: Vec<u16> = (0..=u16::MAX).filter(serves).collect();
        assert!(all.iter().any(|&r| r > 0x2000), "some ability");
        assert!(all.iter().all(|r| asked.contains(r)));
        assert!(asked.len() < 24 * (all.len() + 1));
        assert!(all.iter().all(|&r| book.some_routine(&mut |x| x == r)));
        let answers = |p: &dyn Program| {
            [
                p.has_source_pick(),
                p.links_cards(),
                p.has_source_while(),
                p.has_delayed_source(),
            ]
        };
        println!("{} ids asked: {:?}", asked.len(), answers(book));
        assert_eq!(answers(book), answers(&AnyId(book)));
    }
}

/// Card ids are the input order, token rows follow the cards and back-face
/// rows follow the tokens, so adding two-faced cards after one-faced ones moves
/// no card and no token relative to the cards; a real deck names cards only.
#[test]
fn card_and_token_ids_do_not_move() {
    let Some(p) = pool() else { return };
    let dir = ogram::default_dir().expect("the release is present");
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let tok = all
        .iter()
        .find(|l| l.oracle_id == TOKEN_MAKER)
        .expect("the token-making card is in the release");
    let mut one: Vec<&Lowered> = vec![tok];
    one.extend(p[3..].iter());
    let plain = RealBook::of(&one).expect("one-faced cards enter");
    let mut two = one.clone();
    two.extend(p[..3].iter());
    let book = RealBook::of(&two).expect("two-faced cards enter");
    assert_eq!(
        (plain.len(), book.len()),
        (6, 9),
        "back faces are not cards"
    );
    for card in 1..=6u16 {
        assert_eq!(plain.face(card, 0), book.face(card, 0), "card {card}");
    }
    // The token row is the first past the cards, in both programs.
    assert_eq!(plain.row(7).map(|r| r.types), Some(types::ARTIFACT));
    assert_eq!(book.row(10).map(|r| r.types), Some(types::ARTIFACT));
    assert_eq!(
        plain.row(8).map(|r| r.types),
        None,
        "no row after the token"
    );
    // The back faces follow the token: the modal land's is a land.
    assert_ne!(book.row(11).map_or(0, |r| r.types) & types::LAND, 0);
    assert_eq!(book.layout(7), layout::MODAL, "card ids follow the input");
    assert_eq!(book.layout(9), layout::TRANSFORMING);
    // The real decks name cards only: no deck holds a back-face row id.
    let Ok(r) = real::load() else { return };
    let n = r.book.len();
    assert!(r.decks.iter().flatten().all(|&c| usize::from(c) <= n));
    assert_eq!(r.facts.len(), n + 1, "facts per card id");
    assert_eq!(r.book.name_count() as usize, n);
}

/// CR 701.27a, 712.15, 712.6d, 122.1: a transforming card's own activated
/// ability "transform this" resolves through the real program; the permanent
/// is the same object, now back face up with the back face's characteristics,
/// its mana value still the front's, and its counters and damage kept.
#[test]
fn a_transform_ability_turns_the_permanent_over() {
    let Some(dir) = ogram::default_dir() else {
        println!("real_faces: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let card = all
        .iter()
        .find(|l| l.oracle_id == TRANSFORMER)
        .expect("the card is in the release");
    assert_eq!(card.layout, Layout::Transforming);
    let mut v = vec![card.clone()];
    for t in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        v.push(
            all.iter()
                .find(|l| {
                    l.card.supertypes.contains(&Supertype::Basic)
                        && l.card.subtypes.iter().any(|s| s == t)
                        && l.card.abilities.len() == 1
                })
                .unwrap_or_else(|| panic!("a basic land of subtype {t}"))
                .clone(),
        );
    }
    let refs: Vec<&Lowered> = v.iter().collect();
    let mut w = W::new(
        RealBook::of(&refs).expect("the cards enter the real program"),
        true,
    );
    let (front, back) = (w.book.face(1, 0), w.book.face(1, 1));
    assert_ne!(
        (front.power, front.toughness),
        (back.power, back.toughness),
        "the faces differ"
    );
    assert!(front.mana_value > 0, "the front carries the mana value");
    assert_eq!(back.mana_value, 0, "the back has no cost of its own");
    for s in 0..4u8 {
        for card in 2..=6u16 {
            for _ in 0..2 {
                w.place(s, card, zone::battlefield(n4::N));
            }
        }
        w.place(s, 1, zone::battlefield(n4::N));
    }
    let slots: Vec<u16> = (0..4).map(|s| w.slot_of(1, s)).collect();
    // A +1/+1 counter and one marked damage, put on every copy.
    w.with(|cx| {
        for &sl in &slots {
            let o = ObjRef {
                slot: sl,
                incarnation: cx.g.slots[usize::from(sl)].incarnation,
            }
            .to_u32();
            let b = cx.batch().unwrap();
            let add = Event::new(Kind::AddCounters, b)
                .with_a(o)
                .with_c(u32::from(PLUS_ONE) | 1 << 8);
            cx.emit_with(&add, &[]).unwrap();
            let hit = Event::new(Kind::MarkDamage, b)
                .with_a(o)
                .with_b(o)
                .with_c(1);
            cx.emit_with(&hit, &[]).unwrap();
        }
    });
    let before: Vec<_> = slots.iter().map(|&s| w.g.slots[usize::from(s)]).collect();
    let activates = |x: u32| {
        class_of(x) == class::ACTIVATE
            && slots
                .iter()
                .any(|&s| gx_core::control::activate::split(arg_of(x)).0 == s)
    };
    let o = w.step();
    let (d, i) = w.until_listed(o, activates);
    let (l, _) = w.list(&d);
    let slot = slots
        .iter()
        .copied()
        .find(|&s| gx_core::control::activate::split(arg_of(l[i as usize])).0 == s)
        .expect("the activation names a placed copy");
    let was = before[slots.iter().position(|&s| s == slot).unwrap()];
    assert_eq!(was.face, 0, "it starts front face up");
    let mut o = w.apply(&d, i);
    // Pass priority until the ability has resolved (the face bit moved).
    for _ in 0..4000 {
        if w.g.slots[usize::from(slot)].face == 1 {
            break;
        }
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let at = if d.kind == DecisionKind::Priority {
            let (l, n) = w.list(&d);
            l[..n]
                .iter()
                .position(|&x| class_of(x) == class::PASS)
                .unwrap_or(0) as u16
        } else {
            w.plain(&d)
        };
        o = w.apply(&d, at);
    }
    let now = w.g.slots[usize::from(slot)];
    assert_eq!(now.face, 1, "it is back face up (CR 701.27a)");
    assert_eq!(
        (now.incarnation, now.zone, now.controller()),
        (was.incarnation, was.zone, was.controller()),
        "the same object, still on the battlefield (CR 712.15, 701.27f)"
    );
    assert_eq!(
        (now.counters_0, now.damage),
        (was.counters_0, was.damage),
        "counters and damage are kept (CR 712.15)"
    );
    assert_eq!(now.counters_0 >> 8, 1, "the counter is there");
    assert_eq!(now.damage, 1, "the damage is there");
    // The characteristics are the back face's, the mana value the front's
    // (CR 712.6d), as the derived view reads them.
    let g = &*w.g;
    chars::pull(g, &mut *w.d, &w.book, &mut *w.x).unwrap();
    let e = chars::get(&w.d.view(), usize::from(slot)).expect("live slot");
    let (front, back) = (w.book.face(1, 0), w.book.face(1, 1));
    assert_ne!(back.types & types::CREATURE, 0, "the back is a creature");
    assert_eq!(chars::types(&e), back.types, "the back face's types");
    assert_eq!(
        u64::from(chars::colours(&e)),
        chars::colour_byte(u64::from(back.colours)),
        "the back face's colours"
    );
    let v = w.d.view();
    assert_eq!(
        (
            chars::power(&v, usize::from(slot)),
            chars::toughness(&v, usize::from(slot))
        ),
        (Some(back.power + 1), Some(back.toughness + 1)),
        "the back face's size, with the +1/+1 counter kept"
    );
    assert_eq!(
        e.mana_value, front.mana_value,
        "the front's value (CR 712.6d)"
    );
    assert!(front.mana_value > 0 && back.mana_value == 0);
}

/// An invented meld card named `name` (CR 701.42): a plain creature, with the pair it names.
fn meld_card(name: &str, pair: Option<(&str, &str)>) -> Lowered {
    Lowered {
        name: name.to_owned(),
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            ..Card::default()
        },
        layout: Layout::Meld,
        meld: pair.map(|(p, m)| (p.to_owned(), m.to_owned())),
        ..Lowered::default()
    }
}

/// The program serves a meld pair by card id (CR 701.42b, 713.1): each front's partner and the
/// card the two make, read from the names the records give. A card that names a partner or a
/// result the program does not hold has no pair, and the melded card has none of its own. Needs
/// no card data.
#[test]
fn a_meld_pair_is_served_by_card_id() {
    let cards = [
        meld_card("front one", Some(("front two", "both"))),
        meld_card("front two", Some(("front one", "both"))),
        meld_card("both", None),
        meld_card("lone front", Some(("front one", "absent"))),
    ];
    let book = RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("the cards compile");
    assert_eq!(book.meld_pair(1), Some((2, 3)));
    assert_eq!(book.meld_pair(2), Some((1, 3)));
    assert_eq!(book.meld_pair(3), None, "the melded card names no partner");
    assert_eq!(book.meld_pair(4), None, "its result is not in the program");
    assert_eq!(book.meld_pair(0), None);
    assert_eq!(book.meld_pair(9), None);
    for card in 1..=4 {
        assert_eq!(book.layout(card), layout::MELD, "card {card}");
    }
    assert!(book.features().faces, "a program with a meld pair has non-normal layouts");
}

/// A program with no meld card serves no pair and no meld layout.
#[test]
fn a_program_without_meld_cards_serves_no_pair() {
    let plain = Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            ..Card::default()
        },
        ..Lowered::default()
    };
    let book = RealBook::of(&[&plain]).expect("the card compiles");
    assert_eq!(book.meld_pair(1), None);
    assert_ne!(book.layout(1), layout::MELD);
}

/// A "partner with" card's pair is the card it names and no melded card (CR 702.124j): the
/// name its entry search reads. The program has no non-normal layout for it, and a name the
/// program does not hold gives no pair. Needs no card data.
#[test]
fn a_partner_with_card_is_paired_with_the_card_it_names() {
    use gx_front::ir::ability::Ability;
    use gx_front::ir::keyword::Keyword;
    let with = |name: &str, mate: &str| Lowered {
        name: name.to_owned(),
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            abilities: vec![Ability::Keyword(Keyword::PartnerWith(mate.to_owned()))],
            ..Card::default()
        },
        ..Lowered::default()
    };
    let cards = [with("mate one", "mate two"), with("mate two", "mate one"), with("lone", "absent")];
    let book = RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("the cards compile");
    assert_eq!(book.meld_pair(1), Some((2, 0)));
    assert_eq!(book.meld_pair(2), Some((1, 0)));
    assert_eq!(book.meld_pair(3), None, "the named card is not in the program");
    assert!(!book.features().faces, "a partner pair is no face");
}
