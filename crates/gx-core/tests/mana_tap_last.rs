//! Payment of a cast through mana abilities whose cost taps another permanent
//! or exiles a card from a graveyard: they are spent last, the window lists one
//! only while the total stays payable, and automatic payment never picks the
//! object a tap takes (CR 601.2g, 605.3a, 602.2b, 118.10, 406.2; #3783).
//! Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1;
const FOREST: u16 = 2; // Land: "{T}: Add {G}"
const TAPPER: u16 = 3; // Artifact: "{T}, Tap an untapped permanent you control: Add {R}"
const BODY: u16 = 4; // Vanilla creature
const YARDER: u16 = 5; // Artifact: "{T}, Exile a card from your graveyard: Add {R}"
const RELIC_ART: u16 = 7; // Vanilla artifact
const PAIR: u16 = 6; // Creature: "Tap two untapped creatures you control: Add {R}"

const fn w(t: u8) -> u32 {
    mana::word(mana::key(0, t, mana::GENERIC), 1)
}
const COLS: [[u32; 1]; 5] = [[w(0)], [w(1)], [w(2)], [w(3)], [w(4)]];
const RED: usize = 3;
const GREEN: usize = 4;

const fn leg_of(kind: u8, n: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
const LEGS: [Leg; 3] = [
    leg_of(leg::TAP_UNTAPPED, 1, 0),
    leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 1, ty::CREATURE),
    leg_of(leg::TAP_UNTAPPED, 2, ty::CREATURE),
];

struct Book {
    add: [Op; 2],
    cost: Pips,
}
impl Book {
    fn mana(&self, r: u16, tap: bool, col: usize, costs: &'static [Leg]) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.add, COLS.get(col)?, r);
        Some(a)
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 8 * card + u16::from(i);
        match (card, i) {
            (FOREST, 0) => self.mana(r, true, GREEN, &[]),
            (TAPPER, 0) => self.mana(r, true, RED, &LEGS[0..1]),
            (YARDER, 0) => self.mana(r, true, RED, &LEGS[1..2]),
            (PAIR, 0) => self.mana(r, false, RED, &LEGS[2..3]),
            _ => None,
        }
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            TAPPER | YARDER | RELIC_ART => ty::ARTIFACT,
            BODY | PAIR => ty::CREATURE,
            FOREST => ty::LAND,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine, s.timing) =
            (self.cost, &self.add[1..], 1, SPELL, Timing::Instant);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(100)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features { flex_mana: true, ..Features::NONE }
    }
}

type St = n4::Store;
type Dv = n4::Derived;
const fn p(r: u8, g: u8, n: u8) -> Pips {
    let mut x = [0u8; 8];
    (x[RED], x[GREEN], x[GENERIC]) = (r, g, n);
    x
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}
fn at(seat: u8, k: u32) -> u32 {
    300 + 32 * u32::from(seat) + k
}
impl World {
    /// Every seat controls `cards` (untapped, not summoning sick) and has
    /// `yard` cards in its graveyard; `autopay` is the game option.
    fn new(cards: &[u16], yard: u32, cost: Pips, autopay: bool) -> (Self, Decision) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book { add: [Op::ZERO; 2], cost },
        };
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut w.book.add).unwrap();
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks = [&[SPELL; 20][..]; 4];
        w.with(|cx| {
            let setup = Setup { decks: &decks, life: 20, format: 0 };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
            let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
            for s in 0..4u8 {
                for (k, &card) in cards.iter().enumerate() {
                    let b = cx.batch().unwrap();
                    let ev = Event::zone_move(b, at(s, k as u32), bf, Cause::Create)
                        .with_b(u32::from(card));
                    let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
                    sl.set_controller(s);
                    sl.status &= !status::SICK;
                }
                let gy = pack_dest(zone::graveyard(usize::from(s)), Pos::Top);
                for k in 0..yard {
                    let b = cx.batch().unwrap();
                    let ev = Event::zone_move(b, at(s, 20 + k), gy, Cause::Create)
                        .with_b(u32::from(BODY));
                    cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize].set_owner(s);
                }
            }
        });
        let mut o = w.step();
        let dec = loop {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                break d;
            }
            o = w.apply(&d, 0);
        };
        (w, dec)
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Undo, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .unwrap()
    }
    /// The codes of `d`'s entries.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let n = legal::fill(cx, f, d.kind);
            (0..n).map(|i| legal::nth(cx, f, d.kind, i).unwrap()).collect()
        })
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
}
fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

/// Casts the spell and answers each decision with `pick` until priority again;
/// returns the decisions' kinds and class lists in order.
fn cast(w: &mut World, d: &Decision, mut pick: impl FnMut(&[u32]) -> usize) -> Vec<Vec<u8>> {
    let cast = w.index_of_class(d, class::CAST).expect("the cast is listed");
    let mut o = w.apply(d, cast);
    let mut seen = Vec::new();
    for _ in 0..12 {
        let x = decision(o);
        let cs = w.codes(&x);
        if x.kind == DecisionKind::Priority {
            return seen;
        }
        seen.push(cs.iter().map(|&c| class_of(c)).collect());
        o = w.apply(&x, pick(&cs) as u16);
    }
    panic!("no priority");
}

impl World {
    fn index_of_class(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        self.codes(d).iter().position(|&c| class_of(c) == cls).map(|i| i as u16)
    }
    fn in_graveyard(&self, slot: u32) -> bool {
        let s = &self.g.slots[slot as usize];
        s.zone == zone::graveyard(usize::from(s.owner()))
    }
}

/// CR 601.2g, 118.10: `{1}{G}` with a land, a tap-other source and one other
/// permanent. Automatic payment taps the land first (it is then no candidate of
/// the tap), then activates the source; its cost decision is posed, never made.
#[test]
fn autopay_taps_the_land_then_poses_the_tap_cost() {
    let (mut w, d) = World::new(&[FOREST, TAPPER, BODY], 0, p(0, 1, 1), true);
    let seat = d.seat;
    let seen = cast(&mut w, &d, |_| 0);
    assert_eq!(seen, vec![vec![class::CHOOSE]], "one cost decision, no window");
    assert!(w.tapped(at(seat, 0)) && w.tapped(at(seat, 1)) && w.tapped(at(seat, 2)));
    assert_eq!(w.stack_len(), 1);
}

/// The same board where the lands alone pay: the tap-other source is spent last,
/// so it stays untapped and nothing is asked.
#[test]
fn autopay_leaves_the_tap_source_when_lands_pay() {
    let (mut w, d) = World::new(&[FOREST, FOREST, TAPPER, BODY], 0, p(0, 1, 1), true);
    let seat = d.seat;
    let seen = cast(&mut w, &d, |_| 0);
    assert!(seen.is_empty(), "{seen:?}");
    assert!(w.tapped(at(seat, 0)) && w.tapped(at(seat, 1)));
    assert!(!w.tapped(at(seat, 2)) && !w.tapped(at(seat, 3)));
    assert_eq!(w.stack_len(), 1);
}

/// Two candidates for the tap: the rule poses both and takes neither (owner
/// question #4440); the answer taps the one the player picks.
#[test]
fn autopay_leaves_the_choice_of_the_tapped_permanent() {
    let (mut w, d) = World::new(&[TAPPER, BODY, RELIC_ART], 0, p(0, 0, 1), true);
    let seat = d.seat;
    let seen = cast(&mut w, &d, |cs| cs.len() - 1);
    assert_eq!(seen, vec![vec![class::CHOOSE, class::CHOOSE]]);
    assert!(w.tapped(at(seat, 0)) && !w.tapped(at(seat, 1)) && w.tapped(at(seat, 2)));
}

/// CR 406.2, 601.2g: a graveyard-exile source is spent after the land, and not
/// at all when the lands pay.
#[test]
fn autopay_exiles_from_the_graveyard_last() {
    let (mut w, d) = World::new(&[FOREST, YARDER], 1, p(0, 1, 1), true);
    let seat = d.seat;
    cast(&mut w, &d, |_| 0);
    assert!(w.tapped(at(seat, 0)) && w.tapped(at(seat, 1)));
    assert!(!w.in_graveyard(at(seat, 20)), "the card was exiled");
    let (mut w, d) = World::new(&[FOREST, FOREST, YARDER], 1, p(0, 1, 1), true);
    let seat = d.seat;
    cast(&mut w, &d, |_| 0);
    assert!(!w.tapped(at(seat, 2)) && w.in_graveyard(at(seat, 20)));
}

/// Without the leg's need the cast is not listed (CR 601.2g): a lone source
/// and one with no graveyard card.
#[test]
fn no_cast_without_what_the_leg_needs() {
    for (cards, yard) in [(&[TAPPER][..], 0), (&[YARDER], 0)] {
        let (mut w, d) = World::new(cards, yard, p(0, 0, 1), true);
        assert!(w.index_of_class(&d, class::CAST).is_none(), "{cards:?}");
    }
}
