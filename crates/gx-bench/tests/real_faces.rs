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

use gx_bench::real::{self, RealBook};
use gx_compile::layout::types;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::cost::ManaCost;
use gx_front::ir::filter::CardType;
use gx_front::ir::filter::Supertype;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{Event, EventKind as Kind};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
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

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    /// The slot of each (card id, seat) placed by [`W::place`].
    slots: Vec<(u16, u8, u16)>,
}

impl W {
    /// Four seats; each library 40 cards cycling the first card ids. With
    /// `autopay` off, mana abilities are listed (CR 605.3a).
    fn new(book: RealBook, autopay: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            slots: Vec::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            game::start_with(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
                Options { autopay },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }
    /// Puts a new copy of `card` into zone `to` of seat `s`, as owned and
    /// controlled by `s`, before the first step; returns its slot.
    fn place(&mut self, s: u8, card: u16, to: u8) -> u16 {
        let slot = 400 + self.slots.len() as u32;
        let r = self.with(|cx| {
            let b = cx.batch().unwrap();
            let dest = pack_dest(to, Pos::Bottom);
            let ev = Event::zone_move(b, slot, dest, Cause::Create)
                .with_b(u32::from(card) | u32::from(s) << 24);
            let r = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[usize::from(r.slot)].set_controller(s);
            r.slot
        });
        self.slots.push((card, s, r));
        r
    }
    fn slot_of(&self, card: u16, seat: u8) -> u16 {
        self.slots
            .iter()
            .find(|x| x.0 == card && x.1 == seat)
            .expect("placed")
            .2
    }
    /// The entry that keeps a hand, passes a declaration, or else the first.
    fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        let want = match d.kind {
            DecisionKind::Mulligan => class::KEEP,
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => class::DONE,
            _ => return 0,
        };
        l[..n]
            .iter()
            .position(|&x| class_of(x) == want)
            .unwrap_or(0) as u16
    }
    /// Answers plainly until a priority decision whose list holds an entry
    /// `want` accepts; returns the decision and that entry's index.
    fn until_listed(&mut self, mut o: Outcome, want: impl Fn(u32) -> bool) -> (Decision, u16) {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                let (l, n) = self.list(&d);
                if let Some(i) = l[..n].iter().position(|&x| want(x)) {
                    return (d, i as u16);
                }
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("the entry was never listed");
    }
    /// Five basic lands of each kind (card ids 4 to 8) for seat `s` on its battlefield.
    fn lands(&mut self, s: u8) {
        for card in 4..=8u16 {
            for _ in 0..2 {
                self.place(s, card, zone::battlefield(n4::N));
            }
        }
    }
}

/// `x` is a `SPECIAL` land play of `slot` with face `face` (CR 305.1, 712.9).
fn is_play(x: u32, slot: u16, face: u8) -> bool {
    class_of(x) == class::SPECIAL && gx_core::control::land::split(arg_of(x)) == (slot, face)
}

/// The program serves each two-faced card's layout and faces (CR 712.1, 712.6).
#[test]
fn the_program_serves_the_faces() {
    let Some(p) = pool() else { return };
    let refs: Vec<&Lowered> = p.iter().collect();
    let book = RealBook::of(&refs).expect("the cards enter the real program");
    assert!(book.has_faces(), "a card has a second face");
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
    assert_ne!(book.subtypes(2, 1), [1; 4], "subtypes resolve by face");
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

/// Card ids are the input order, token rows follow the cards and back-face
/// rows follow the tokens, so adding two-faced cards after one-faced ones moves
/// no card and no token relative to the cards; an existing real deck's ids are
/// golden values taken before back faces entered the program.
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
    let Ok(r) = real::load() else { return };
    assert_eq!(r.book.len(), 966, "cards in the program");
    assert_eq!(r.decks[0][..3], [20, 29, 93]);
    assert_eq!(r.decks[1][..3], [19, 23, 144]);
    assert_eq!(r.decks[2][..3], [153, 245, 315]);
    assert_eq!(r.decks[3][..3], [33, 78, 171]);
    assert_eq!(r.decks[0][57..62], [489, 500, 506, 741, 741]);
    assert_eq!(r.facts.len(), 967, "facts per card id");
    assert_eq!(r.book.name_count(), 966);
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
    assert_eq!(was.status & zone::status::TRANSFORMED, 0);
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
    assert_ne!(
        now.status & zone::status::TRANSFORMED,
        0,
        "TRANSFORMED is set"
    );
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
