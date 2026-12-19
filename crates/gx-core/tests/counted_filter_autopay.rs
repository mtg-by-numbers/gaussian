//! Automatic payment and listing for a mana ability that costs mana and adds a
//! counted amount read from the board (CR 601.2g, 605.1a, 605.3a, 605.3b,
//! 608.2h; Part of #4710), and a free one that puts a counter on itself
//! before it counts them (CR 106.4, 122.1, 608.2c; #6247). Invented cards
//! only; zero allocations armed.

gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::filter::{Clause, Filter, MAX_CLAUSES, patch, sig, status as fstatus};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, features::Features, zone_bit};

type St = n4::Store;
type J = Undo;

const SPELL: u16 = 1;
const PALE_FLAT: u16 = 2; // Land: `{T}: Add {C}`
const COUNT_PRISM: u16 = 3; // Artifact: `{1}, {T}: Add {G}` per land you control
const DEEP_BASIN: u16 = 4; // Land: `{2}, {T}: Add {B}` per land you control
const SIDE_PRISM: u16 = 5; // Artifact: `{1}, {T}: Add {G}` per land + gain 1 life
const UNTAPPED_PRISM: u16 = 6; // Artifact: `{1}, {T}: Add {G}` per untapped land
const COUNTER_PRISM: u16 = 7; // Artifact: `{1}, {T}`, remove counter: Add `{G}` per counter
const GROW_PRISM: u16 = 8; // Artifact: `{T}`: put a counter on it, then add `{G}` per counter
const ODD_PRISM: u16 = 9; // Artifact: `{T}`: put a counter of another kind, then as GROW_PRISM

const KC: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const ONE: Pips = [0, 0, 0, 0, 0, 0, 0, 1];
const TWO: Pips = [0, 0, 0, 0, 0, 0, 0, 2];
const DECK: [u16; 20] = [SPELL; 20];
const REMOVE_CTR: [Leg; 1] = [Leg {
    kind: leg::REMOVE_COUNTERS_SELF,
    n: 1 | (9 << 8),
    filter: Filter::ANY,
}];

fn encode_filter(untapped: bool) -> [u32; 16] {
    let want = u128::from(gx_compile::layout::types::LAND) << sig::TYPES
        | u128::from(zone_bit::BATTLEFIELD) << sig::ZONE;
    let mask = want | if untapped { 1u128 << (sig::STATUS + fstatus::TAPPED) } else { 0 };
    let clause = Clause { mask, want, patch: patch::CTRL_EQ };
    let f = Filter { clauses: [clause; MAX_CLAUSES], n: 1, ..Filter::ANY }.with_reads();
    let mut out = [0u32; 16];
    let n = f.encode(&mut out);
    assert!(n > 0 && n <= out.len());
    out
}

struct Book {
    spell: [Op; 2],
    add_one: [Op; 3],
    counted_g: [Op; 7],
    counted_b: [Op; 7],
    side_g: [Op; 8],
    ctr_g: [Op; 7],
    grow_g: [Op; 8],
    odd_g: [Op; 8],
    land_consts: [u32; 16],
    untapped_consts: [u32; 16],
    cost: Pips,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let (mut spell, mut add_one) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        let (mut counted_g, mut counted_b, mut side_g, mut ctr_g) =
            ([Op::ZERO; 7], [Op::ZERO; 7], [Op::ZERO; 8], [Op::ZERO; 7]);
        assemble("RET", &mut spell).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_one).unwrap();
        let g = "MUL r1, r0, #256\nMUL r1, r1, #256\nADD r1, r1, #9216\nADD_MANA ctx.controller, r1";
        let b = "MUL r1, r0, #256\nMUL r1, r1, #256\nADD r1, r1, #8704\nADD_MANA ctx.controller, r1";
        assemble(&format!("COUNT r0, #0\n{g}\nRET"), &mut counted_g).unwrap();
        assemble(&format!("COUNT r0, #0\n{b}\nRET"), &mut counted_b).unwrap();
        assemble(&format!("COUNT r0, #0\n{g}\nGAIN_LIFE ctx.controller, #1\nRET"), &mut side_g)
            .unwrap();
        assemble(&format!("COUNT_COUNTERS r0, ctx.self, #0\n{g}\nRET"), &mut ctr_g).unwrap();
        let (mut grow_g, mut odd_g) = ([Op::ZERO; 8], [Op::ZERO; 8]);
        let grow = "ADD_COUNTERS ctx.self, #9, #1\nCOUNT_COUNTERS r0, ctx.self, #9";
        assemble(&format!("{grow}\n{g}\nRET"), &mut grow_g).unwrap();
        let odd = "ADD_COUNTERS ctx.self, #10, #1\nCOUNT_COUNTERS r0, ctx.self, #9";
        assemble(&format!("{odd}\n{g}\nRET"), &mut odd_g).unwrap();
        Self {
            spell,
            add_one,
            counted_g,
            counted_b,
            side_g,
            ctr_g,
            grow_g,
            odd_g,
            land_consts: encode_filter(false),
            untapped_consts: encode_filter(true),
            cost,
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        if i != 0 {
            return None;
        }
        let (cost, ops, consts, costs): (Pips, &[Op], &[u32], &[Leg]) = match card {
            PALE_FLAT => ([0; 8], &self.add_one, &KC, &[]),
            COUNT_PRISM => (ONE, &self.counted_g, &self.land_consts, &[]),
            DEEP_BASIN => (TWO, &self.counted_b, &self.land_consts, &[]),
            SIDE_PRISM => (ONE, &self.side_g, &self.land_consts, &[]),
            UNTAPPED_PRISM => (ONE, &self.counted_g, &self.untapped_consts, &[]),
            COUNTER_PRISM => (ONE, &self.ctr_g, &[], &REMOVE_CTR),
            GROW_PRISM => ([0; 8], &self.grow_g, &[], &[]),
            ODD_PRISM => ([0; 8], &self.odd_g, &[], &[]),
            _ => return None,
        };
        Some(Ability {
            tap: true,
            mana: mana_bit(false, true, false, false),
            cost,
            effect: Spell { ops, consts, regs: 4, routine: 100 + card, ..Spell::EMPTY },
            costs,
            ..Ability::default()
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            PALE_FLAT | DEEP_BASIN => gx_compile::layout::types::LAND,
            COUNT_PRISM | SIDE_PRISM | UNTAPPED_PRISM | COUNTER_PRISM | GROW_PRISM | ODD_PRISM => {
                gx_compile::layout::types::ARTIFACT
            }
            SPELL => gx_compile::layout::types::INSTANT,
            _ => 0,
        };
        Face { types, name: u32::from(card), ..Face::default() }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SPELL).then_some(Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell(SPELL, 0)).flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability_of(r.checked_sub(100)?, 0)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

struct World {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(cost: Pips, cards: &[u16], counters_on_last: u8) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start_with(cx, &Setup { decks: &decks, life: 20, format: 0 }, Options { autopay: true })
                .unwrap();
        });
        for s in 0..4u8 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let ev = Event::zone_move(b, src(s, k as u32), pack_dest(zone::battlefield(4), Pos::Bottom), Cause::Create)
                        .with_b(u32::from(card));
                    let o = cx.emit_with(&ev, &[]).unwrap();
                    if counters_on_last > 0 && k + 1 == cards.len() {
                        let b2 = cx.batch().unwrap();
                        let a = (u32::from(cx.g.slots[o.slot as usize].incarnation) << 16) | u32::from(o.slot);
                        let c = 9 | (u32::from(counters_on_last) << 8);
                        cx.emit_with(&Event::new(EventKind::AddCounters, b2).with_a(a).with_c(c), &[]).unwrap();
                    }
                    o
                });
                let sl = &mut w.g.slots[o.slot as usize];
                sl.set_controller(s);
                sl.status &= !(status::SICK | status::TAPPED);
            }
        }
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn offered(&mut self) -> Option<(Decision, u16)> {
        let mut src = StoreRng;
        let mut o = {
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
        };
        for _ in 0..400 {
            let Outcome::Decision(d) = o else { panic!("{o:?}") };
            if d.kind == DecisionKind::Priority {
                let at = (0..d.count).find(|&i| {
                    self.with(|cx| {
                        let f = cx.frame(d.frame).unwrap();
                        class_of(gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()) == class::CAST
                    })
                });
                if let Some(at) = at {
                    return Some((d, at));
                }
            }
            o = self.apply(&d, 0);
        }
        None
    }

    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS).map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i)))).sum()
    }
}

fn src(seat: u8, k: u32) -> u32 {
    300 + 8 * u32::from(seat) + k
}

const fn pips(b: u8, g: u8) -> Pips {
    let mut p = [0u8; 8];
    (p[2], p[4]) = (b, g);
    let _ = GENERIC;
    p
}

/// CR 601.2g, 605.1a, 605.3a, 605.3b, 608.2h: a cast payable only through a
/// `{1}` or `{2}` counted mana ability is listed and paid automatically with
/// zero allocations; one permanent too few is not listed.
#[test]
fn autopay_pays_cast_through_counted_filter_and_skips_short_board() {
    let board = [PALE_FLAT, PALE_FLAT, PALE_FLAT, COUNT_PRISM];
    let mut w = World::new(pips(0, 3), &board, 0);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.offered().expect("three-green spell listed");
    let seat = d.seat;
    let Outcome::Decision(next) = w.apply(&d, at) else { panic!("expected decision") };
    assert_eq!(armed.disarm(), 0);
    assert_eq!((next.kind, next.seat), (DecisionKind::Priority, seat));
    assert!(w.tapped(src(seat, 0)) && w.tapped(src(seat, 3)));
    assert!(!w.tapped(src(seat, 1)) && !w.tapped(src(seat, 2)));
    assert_eq!((w.pool_units(usize::from(seat)), w.g.history[usize::from(seat)][3]), (0, 1));
    assert!(World::new(pips(0, 4), &board, 0).offered().is_none());

    let deep = [PALE_FLAT, PALE_FLAT, PALE_FLAT, DEEP_BASIN];
    let mut w2 = World::new(pips(4, 0), &deep, 0);
    let armed = gx_alloc::check::arm();
    let (d2, at2) = w2.offered().expect("four-black spell listed");
    let seat2 = d2.seat;
    let Outcome::Decision(next2) = w2.apply(&d2, at2) else { panic!("expected decision") };
    assert_eq!(armed.disarm(), 0);
    assert_eq!((next2.kind, next2.seat), (DecisionKind::Priority, seat2));
    assert!(w2.tapped(src(seat2, 0)) && w2.tapped(src(seat2, 1)) && w2.tapped(src(seat2, 3)));
    assert!(!w2.tapped(src(seat2, 2)));
    assert!(World::new(pips(5, 0), &deep, 0).offered().is_none());
}

/// Automatic payment never activates a counted filter with a side effect: the
/// cast is listed, and the mana window is posed instead.
#[test]
fn autopay_asks_window_for_counted_filter_with_side_effect() {
    let mut w = World::new(pips(0, 3), &[PALE_FLAT, PALE_FLAT, PALE_FLAT, SIDE_PRISM], 0);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.offered().expect("listed with side-effect filter");
    let Outcome::Decision(next) = w.apply(&d, at) else { panic!("expected decision") };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next.kind, DecisionKind::Choose);
}

/// CR 605.3b, 608.2h: a counted amount that paying the ability's own cost can
/// change (reading untapped permanents, or counting counters while removing a
/// counter as a cost) is not counted in the coupled supply.
#[test]
fn unsteady_counted_filter_reading_tapped_or_removed_counters_is_not_counted() {
    let mut w = World::new(pips(0, 3), &[PALE_FLAT, PALE_FLAT, PALE_FLAT, UNTAPPED_PRISM], 0);
    let armed = gx_alloc::check::arm();
    assert!(w.offered().is_none(), "untapped-land count changes when paying {{1}}");
    assert_eq!(armed.disarm(), 0);

    let mut w2 = World::new(pips(0, 3), &[PALE_FLAT, PALE_FLAT, PALE_FLAT, COUNTER_PRISM], 3);
    let armed = gx_alloc::check::arm();
    assert!(w2.offered().is_none(), "counter count changes when removing a counter");
    assert_eq!(armed.disarm(), 0);
}

/// `pips(b, g)` with `n` generic.
const fn and_generic(mut p: Pips, n: u8) -> Pips {
    p[GENERIC] = n;
    p
}

/// CR 106.4, 122.1, 605.3b, 608.2c (#6247): a free mana ability that puts a
/// counter on its source and then adds one green for each such counter is
/// counted after its own counter, so it adds one more than the source holds:
/// with none it pays the green of a `{1}{G}` cast beside a colourless land,
/// with two it pays `{G}{G}{G}`; one more is not listed. A counter of another
/// kind adds nothing to the count.
#[test]
fn a_counter_the_ability_puts_first_is_counted_before_it_adds() {
    let board = [PALE_FLAT, GROW_PRISM];
    let mut w = World::new(and_generic(pips(0, 1), 1), &board, 0);
    let armed = gx_alloc::check::arm();
    assert!(w.offered().is_some(), "{{1}}{{G}} listed through the counter it puts");
    assert_eq!(armed.disarm(), 0);
    assert!(World::new(pips(0, 2), &board, 0).offered().is_none(), "one green from none");
    assert!(World::new(pips(0, 3), &board, 2).offered().is_some(), "three green from two");
    assert!(World::new(pips(0, 4), &board, 2).offered().is_none(), "not four from two");
    let odd = [PALE_FLAT, ODD_PRISM];
    assert!(World::new(pips(0, 1), &odd, 1).offered().is_some(), "the one held, read");
    assert!(World::new(pips(0, 1), &odd, 0).offered().is_none(), "another kind counts none");
}
