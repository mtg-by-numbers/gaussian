//! An escape cast and a mana ability that exiles graveyard cards never pay
//! with one card twice (CR 702.138a, 601.2a, 601.2g-h, 118.3; #6426): the
//! cast is listed only when the graveyard holds the card cast, the cards the
//! escape cost exiles and the cards the mana abilities exile, each once.
//! Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program};

const FILL: u16 = 1;
/// A sorcery with escape: `{R}` and the exile of two other graveyard cards.
const ESC: u16 = 2;
/// An artifact: "{T}, exile a card from your graveyard: add {R}".
const URN: u16 = 3;
/// An artifact: "{T}, exile a creature card from your graveyard: add {R}".
const URN_CR: u16 = 4;
/// A vanilla creature card.
const BODY: u16 = 5;
/// A vanilla noncreature artifact card.
const ROCK: u16 = 6;
/// A land: "{T}: add {R}".
const PEAK: u16 = 7;

const fn leg_of(kind: u8, n: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
const ANY_CARD: [Leg; 1] = [leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 1, 0)];
const CREATURE_CARD: [Leg; 1] = [leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 1, ty::CREATURE)];
const ESCAPE: [Casting; 1] = [Casting {
    flags: flag::ESCAPE,
    pips: [0, 0, 0, 1, 0, 0, 0, 0],
    alt: leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 2, 0),
    ..Casting::NONE
}];
const RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

struct Book([Op; 2]);
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            URN | URN_CR | ROCK => ty::ARTIFACT,
            BODY => ty::CREATURE,
            ESC => ty::SORCERY,
            PEAK => ty::LAND,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == ESC { &ESCAPE } else { &[] }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == ESC).then_some(Spell::EMPTY)?;
        // The printed cost no board here pays: only the escape cast is listed.
        (s.cost, s.ops, s.regs, s.routine) = ([0, 0, 0, 0, 0, 0, 0, 9], &self.0[1..], 1, ESC);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let costs: &'static [Leg] = match (card, i) {
            (URN, 0) => &ANY_CARD,
            (URN_CR, 0) => &CREATURE_CARD,
            (PEAK, 0) => &[],
            _ => return None,
        };
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (true, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, &RED, 100 + card);
        Some(a)
    }
}

type St = n4::Store;

/// Whether seat 0's first priority lists a cast, with `bf` on its battlefield
/// and the escape card then `gy` in its graveyard, in slot order.
fn listed(bf: &[u16], gy: &[u16]) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let (book, decks) = (Book(add), [&[FILL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start(&mut cx, &setup).unwrap();
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let seat = dec.seat;
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let bf_z = pack_dest(zone::battlefield(4), Pos::Bottom);
        let gy_z = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
        for (k, &card) in bf.iter().enumerate() {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 300 + k as u32, bf_z, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(seat);
            sl.status &= !(status::SICK | status::TAPPED);
        }
        for (k, &card) in [ESC].iter().chain(gy).enumerate() {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 400 + k as u32, gy_z, Cause::Create).with_b(u32::from(card));
            cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize].set_owner(seat);
        }
    }
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let count = legal::fill(&mut cx, f, k);
    let hit = (0..count).any(|i| class_of(legal::nth(&mut cx, f, k, i).unwrap()) == class::CAST);
    assert_eq!(armed.disarm(), 0);
    hit
}

/// CR 702.138a, 118.3, 601.2h: the escape cost's two cards and the mana
/// ability's one are three other cards; two are not enough.
#[test]
fn an_escape_cast_and_its_mana_do_not_exile_one_card_twice() {
    assert!(!listed(&[URN], &[BODY, BODY]));
    assert!(listed(&[URN], &[BODY, BODY, BODY]));
    assert!(!listed(&[URN, URN], &[BODY, BODY]));
    assert!(listed(&[URN, URN], &[BODY, BODY, BODY]));
}

/// CR 702.138a: escape may exile any other cards, so it takes the ones the
/// mana ability cannot use (here the noncreature cards), whatever their order.
#[test]
fn an_escape_cast_leaves_the_cards_its_mana_needs() {
    for (gy, want) in [
        (&[BODY, ROCK, ROCK][..], true),
        (&[ROCK, BODY, ROCK], true),
        (&[ROCK, ROCK, BODY], true),
        (&[BODY, BODY, ROCK], true),
        (&[ROCK, ROCK, ROCK], false),
        (&[BODY, ROCK], false),
        (&[BODY, BODY], false),
    ] {
        assert_eq!(listed(&[URN_CR], gy), want, "{gy:?}");
    }
}

/// CR 702.138a, 601.2a: with mana that exiles nothing, the escape cast needs
/// only its two other cards, and a mana ability it starves is not needed.
#[test]
fn an_escape_cast_with_plain_mana_needs_only_its_own_cards() {
    assert!(!listed(&[PEAK], &[ROCK]));
    assert!(listed(&[PEAK], &[ROCK, ROCK]));
    assert!(listed(&[PEAK, URN], &[BODY, BODY]));
    assert!(!listed(&[URN_CR], &[ROCK, ROCK]));
}
