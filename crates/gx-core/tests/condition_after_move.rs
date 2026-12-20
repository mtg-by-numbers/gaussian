//! A cast from the graveyard is listed for the mana its caster's mana
//! abilities make with its card on the stack (CR 601.2a, 602.5b; #6479): an
//! activation condition that counts the graveyard is read without the card
//! cast, as the cast frame reads it. Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::Filter;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program};

const FILL: u16 = 1;
/// A sorcery with escape: `{R}` and the exile of two other graveyard cards.
const ESC: u16 = 2;
/// An artifact: "{T}: add {R}; activate only with three or more cards in your graveyard".
const MANY: u16 = 3;
/// An artifact: "{T}: add {R}; activate only with fewer than three cards in your graveyard".
const FEW: u16 = 4;
/// A land: "{T}: add {R}".
const PEAK: u16 = 5;
/// A vanilla noncreature artifact card.
const ROCK: u16 = 6;

const fn cond(n: u16) -> [Leg; 1] {
    [Leg {
        kind: leg::REQUIRES_CONTROL,
        n: leg::CARDS_IN | n,
        filter: Filter::ANY,
    }]
}
const AT_LEAST_3: [Leg; 1] = cond(3);
const FEWER_THAN_3: [Leg; 1] = cond(spell_legs::CARDS_FEWER | 3);
const ESCAPE: [Casting; 1] = [Casting {
    flags: flag::ESCAPE,
    pips: [0, 0, 0, 1, 0, 0, 0, 0],
    alt: Leg {
        kind: spell_legs::EXILE_FROM_GRAVEYARD,
        n: 2,
        filter: Filter::ANY,
    },
    ..Casting::NONE
}];
const RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

struct Book([Op; 2]);
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            MANY | FEW | ROCK => ty::ARTIFACT,
            ESC => ty::SORCERY,
            PEAK => ty::LAND,
            _ => return f,
        };
        f.name = u32::from(c);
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
            (MANY, 0) => &AT_LEAST_3,
            (FEW, 0) => &FEWER_THAN_3,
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

/// CR 601.2a, 602.5b: the card cast leaves the graveyard before its mana is
/// made, so a condition of three graveyard cards needs three besides it.
#[test]
fn a_graveyard_count_condition_is_read_without_the_card_cast() {
    assert!(!listed(&[MANY], &[ROCK, ROCK]));
    assert!(listed(&[MANY], &[ROCK, ROCK, ROCK]));
}

/// CR 601.2a, 602.5b: a "fewer than" condition the card's move makes true
/// pays for the cast; one it leaves false does not.
#[test]
fn a_fewer_cards_condition_the_move_makes_true_pays_the_cast() {
    assert!(listed(&[FEW], &[ROCK, ROCK]));
    assert!(!listed(&[FEW], &[ROCK, ROCK, ROCK]));
}

/// A mana ability with no condition answers as before: the escape cast is
/// listed with its two other cards, beside a condition that fails either way.
#[test]
fn mana_without_a_condition_is_unchanged() {
    assert!(listed(&[PEAK], &[ROCK, ROCK]));
    assert!(listed(&[PEAK, MANY], &[ROCK, ROCK]));
    assert!(!listed(&[MANY, FEW], &[ROCK]));
}
