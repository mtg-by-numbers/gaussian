//! An alternative cost on the face, chosen at cast (CR 601.2b, 118.9,
//! 601.2h; docs/hld/05-cast-resolve.md "Alternative cost"). Invented card:
//!
//! - "Stub Trap": an instant costing `{3}{W}` whose controller may pay `{W}`
//!   or tap four untapped permanents they control instead of its mana cost.
//! - "Stub Bear": a creature.
//!
//! Three casts: the printed cost paid (the alternative declined), the
//! alternative paid ({W} and four taps of five candidates), and an
//! alternative that cannot be paid (two candidates) rolling the cast back.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{arg_of, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Leg, Pips, Spell, Target, leg};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static, zone_bit};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const TRAP: u16 = 2;
const BEAR: u16 = 3;
const OVERLOAD: u16 = 4;
const CLEAVE: u16 = 5;
const COPY: u16 = 6;
const ROUTINE: u16 = 100;
const OV_ROUTINE: u16 = 101;
const CL_ROUTINE: u16 = 102;
const CP_ROUTINE: u16 = 103;

use gx_compile::layout::types::CREATURE;

/// `{3}{W}` and the alternative's `{W}`.
const THREE_WHITE: Pips = [1, 0, 0, 0, 0, 0, 0, 3];
const WHITE: Pips = [1, 0, 0, 0, 0, 0, 0, 0];
const ONE: Pips = [0, 0, 0, 0, 0, 0, 0, 1];
const THREE: Pips = [0, 0, 0, 0, 0, 0, 0, 3];

static OV_TGTS: [Target; 1] = [Target::plain(zone_bit::BATTLEFIELD, CREATURE, false)];
static CL_TGTS: [Target; 2] = [OV_TGTS[0], Target::plain(0, 0, true)];
static CP_TGTS: [Target; 1] = [Target::plain(zone_bit::STACK, 0, false)];

struct Book {
    ret: [Op; 2],
    ov: ([Op; 8], usize, [Casting; 1]),
    cl: ([Op; 8], usize, [Casting; 1]),
    cp: ([Op; 4], usize),
    alt: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let (mut ov_ops, mut cl_ops, mut cp_ops) = ([Op::ZERO; 8], [Op::ZERO; 8], [Op::ZERO; 4]);
        let ov_n = assemble(
            "GET r1, ctx.self, #17\nJUMP_IF r1, #4\nLOSE_LIFE ctx.controller, #1\nRET\nLOSE_LIFE ctx.controller, #5\nRET",
            &mut ov_ops,
        )
        .unwrap()
            + 1;
        let cl_n = assemble(
            "GET r2, ctx.self, #17\nJUMP_IF r2, #4\nLOSE_LIFE ctx.controller, #1\nRET\nLOSE_LIFE r1, #3\nRET",
            &mut cl_ops,
        )
        .unwrap()
            + 1;
        let cp_n =
            assemble("COPY_STACK_OBJECT r1, r0, ctx.controller\nRET", &mut cp_ops).unwrap() + 1;
        let gated = |unpaid, paid| Casting {
            flags: flag::ALTERNATIVE,
            pips: THREE,
            unpaid_targets: unpaid,
            paid_targets: paid,
            ..Casting::NONE
        };
        Self {
            ret,
            ov: (ov_ops, ov_n, [gated(0b01, 0)]),
            cl: (cl_ops, cl_n, [gated(0b01, 0b10)]),
            cp: (cp_ops, cp_n),
            alt: [Casting {
                flags: flag::ALTERNATIVE,
                pips: WHITE,
                alt: Leg {
                    kind: leg::TAP_UNTAPPED,
                    n: 4,
                    filter: Filter::ANY,
                },
                ..Default::default()
            }],
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            BEAR => CREATURE,
            _ => 0,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        let r = match card {
            TRAP => ROUTINE,
            OVERLOAD => OV_ROUTINE,
            CLEAVE => CL_ROUTINE,
            COPY => CP_ROUTINE,
            _ => return None,
        };
        self.spell_by_routine(r)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        let mk = |cost, targets, ops, regs| Spell {
            cost,
            targets,
            ops,
            regs,
            routine: r,
            ..Spell::EMPTY
        };
        Some(match r {
            ROUTINE => mk(THREE_WHITE, &[], &self.ret, 1),
            OV_ROUTINE => mk(ONE, &OV_TGTS, &self.ov.0[..self.ov.1], 3),
            CL_ROUTINE => mk(ONE, &CL_TGTS, &self.cl.0[..self.cl.1], 3),
            CP_ROUTINE => mk([0; 8], &CP_TGTS, &self.cp.0[..self.cp.1], 3),
            _ => return None,
        })
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            TRAP => &self.alt,
            OVERLOAD => &self.ov.2,
            CLEAVE => &self.cl.2,
            _ => &[],
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    placed: [u32; 4],
}

fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

fn in_hand(seat: u8, k: u32) -> u32 {
    480 + 10 * u32::from(seat) + k
}

fn hand_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, 0))
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            placed: [0; 4],
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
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
    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }
    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }
    fn board(&mut self, seat: u8, cards: &[u16]) -> Vec<ObjRef> {
        let bf = zone::battlefield(4);
        cards
            .iter()
            .map(|&c| {
                let k = self.placed[usize::from(seat)];
                self.placed[usize::from(seat)] += 1;
                self.put(at(seat, k), c, seat, bf)
            })
            .collect()
    }
    fn hand(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::hand(usize::from(seat));
        u32::from(self.put(in_hand(seat, k), card, seat, z).slot)
    }
    /// `n` mana of type `ty` (0 W, 5 generic) into `seat`'s pool.
    fn pool(&mut self, seat: u8, ty: u8, n: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
        self.em(|b| {
            Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n))
        });
    }
    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[usize::from(o.slot)].status & zone::status::TAPPED != 0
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
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let codes = self.codes(d);
        codes.iter().position(|&c| c == want).map(|i| i as u16)
    }
    /// The first priority decision at which a cast is offered.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..4000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                if self.codes(&d).iter().any(|&c| class_of(c) == class::CAST) {
                    return d;
                }
                // The pool empties when a step ends: keep the caster's {W}
                // and {3} in it through the round that reaches its priority.
                self.pool(0, 0, 1);
                self.pool(0, 5, 3);
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
    /// Casts `want` answering every `Choose` with entry 0 (the printed cost
    /// at the alternative question), the priority decision after 601.2i.
    fn cast_printed(&mut self, d: &Decision, want: u32) -> Decision {
        let i = self.index_of(d, want).expect("listed");
        let armed = gx_alloc::check::arm();
        let mut p = decision(self.apply(d, i));
        while p.kind == DecisionKind::Choose {
            p = decision(self.apply(&p, 0));
        }
        assert_eq!(armed.disarm(), 0);
        assert_eq!(p.kind, DecisionKind::Priority, "601.2i");
        p
    }
    /// Casts `want`, answers the alternative question with 1, then `picks`
    /// tap picks with entry 0; the next decision after them.
    fn cast_alternative(&mut self, d: &Decision, want: u32, picks: usize) -> Decision {
        let i = self.index_of(d, want).expect("listed");
        let mut p = decision(self.apply(d, i));
        assert_eq!((p.kind, p.count), (DecisionKind::Choose, 2), "ways to pay");
        p = decision(self.apply(&p, 1));
        for _ in 0..picks {
            assert_eq!(p.kind, DecisionKind::Choose, "tap pick");
            p = decision(self.apply(&p, 0));
        }
        p
    }
    fn stall(&mut self, mut p: Decision) -> Decision {
        while p.kind == DecisionKind::Choose {
            p = decision(self.apply(&p, 0));
        }
        p
    }
    fn zone_of(&self, slot: u32) -> u8 {
        self.g.slots[slot as usize].zone
    }
    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let i = self.index_of(d, want).expect("listed");
        decision(self.apply(d, i))
    }
    fn pass_all(&mut self, mut d: Decision) -> Decision {
        for _ in 0..4 {
            assert_eq!(d.kind, DecisionKind::Priority);
            d = decision(self.apply(&d, 0));
        }
        d
    }
    fn target_args(&mut self, d: &Decision) -> Vec<u32> {
        self.codes(d)
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .map(arg_of)
            .collect()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// A caster with `candidates` creatures and `{W}` plus `{3}` in the pool.
fn ready(candidates: usize) -> (World, u32, Vec<ObjRef>) {
    let mut w = World::new();
    let bears = w.board(0, &vec![BEAR; candidates]);
    let slot = w.hand(0, 0, TRAP);
    (w, slot, bears)
}

/// CR 601.2b, 118.9: declining the alternative pays the printed `{3}{W}` and
/// taps nothing.
#[test]
fn the_printed_cost_is_paid_when_the_alternative_is_declined() {
    let (mut w, slot, bears) = ready(5);
    let d = w.until_cast();
    let before = w.pool_units(0);
    let p = w.cast_printed(&d, hand_code(slot));
    assert_eq!(w.zone_of(slot), zone::stack(4), "601.2i");
    assert_eq!(w.pool_units(0), before - 4, "{{3}}{{W}} paid");
    assert_eq!(bears.iter().filter(|&&o| w.tapped(o)).count(), 0);
    assert_eq!(
        gx_state::facts::get(w.g.facts[usize::from(slot as u16)], gx_state::facts::ALT),
        0,
        "no alternative cost designated"
    );
    let _ = p;
}

/// CR 601.2b, 118.9, 601.2h: the alternative pays `{W}` at 601.2f and taps
/// four of the five candidates at 601.2h; the fifth stays untapped and the
/// three generic mana stay in the pool.
#[test]
fn the_alternative_cost_pays_w_and_taps_four() {
    let (mut w, slot, bears) = ready(5);
    let d = w.until_cast();
    let before = w.pool_units(0);
    let p = w.cast_alternative(&d, hand_code(slot), 4);
    let p = w.stall(p);
    assert_eq!(p.kind, DecisionKind::Priority, "601.2i");
    assert_eq!(w.zone_of(slot), zone::stack(4));
    assert_eq!(w.pool_units(0), before - 1, "only {{W}} paid");
    let tapped = bears.iter().filter(|&&o| w.tapped(o)).count();
    assert_eq!(tapped, 4, "four tapped, the fifth untouched");
    assert_eq!(
        gx_state::facts::get(w.g.facts[usize::from(slot as u16)], gx_state::facts::ALT),
        1,
        "the alternative cost id is designated on the stack object"
    );
}

/// CR 601.2b, 601.2f, 118.6: two candidates cannot pay four taps, so the
/// alternative is not offered: the cast poses no question of which cost and
/// takes the printed one (before #2364 the question was posed and the cast
/// abandoned once the alternative was chosen).
#[test]
fn an_unpayable_alternative_tap_is_not_offered() {
    let (mut w, slot, bears) = ready(2);
    let d = w.until_cast();
    let i = w.index_of(&d, hand_code(slot)).expect("listed");
    let p = decision(w.apply(&d, i));
    assert_ne!(p.kind, DecisionKind::Choose, "no question of which cost");
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.zone_of(slot), zone::stack(4), "cast at its printed cost");
    assert_eq!(bears.iter().filter(|&&o| w.tapped(o)).count(), 0);
}

/// CR 702.96, 118.9, 601.2b, 601.2c, 707.10c: `UnpaidAltOnly` targets are
/// skipped when overloaded, auto-taken on an empty board, and preserved on a
/// stack copy.
#[test]
fn overload_gates_targets_and_copy_keeps_branch() {
    let mut w = World::new();
    let sp = w.hand(0, 0, OVERLOAD);
    let d = w.until_cast();
    let d = w.pick(&d, hand_code(sp));
    assert_eq!(d.kind, DecisionKind::Priority, "empty board auto-overloads");
    let _ = w.pass_all(d);
    assert_eq!(w.g.seats[0].life, 35);

    let mut w = World::new();
    let c = w.board(1, &[BEAR])[0];
    let sp = w.hand(0, 0, OVERLOAD);
    let d = w.until_cast();
    let d = w.pick(&d, hand_code(sp));
    assert_eq!(d.topic, Topic::Announce);
    let d = w.pick(&d, code(class::CHOOSE, 0));
    assert_eq!(
        (d.topic, w.target_args(&d)),
        (Topic::Target, vec![16 + u32::from(c.slot)])
    );
    let d = w.pick(&d, code(class::CHOOSE, 16 + u32::from(c.slot)));
    let _ = w.pass_all(d);
    assert_eq!(w.g.seats[0].life, 39);

    let mut w = World::new();
    let _ = w.board(1, &[BEAR]);
    let (sp, cp) = (w.hand(0, 0, OVERLOAD), w.hand(0, 1, COPY));
    let d = w.until_cast();
    let d = w.pick(&d, hand_code(sp));
    let d = w.pick(&d, code(class::CHOOSE, 1));
    assert_eq!(d.kind, DecisionKind::Priority);
    let d = w.pick(&d, hand_code(cp));
    let d = w.pick(&d, code(class::CHOOSE, 16 + sp));
    let d = w.pass_all(d);
    assert_eq!(d.kind, DecisionKind::Priority, "copy asks no targets");
    let d = w.pass_all(d);
    let _ = w.pass_all(d);
    assert_eq!(w.g.seats[0].life, 30);
}

/// CR 702.148, 118.9, 601.2b, 601.2c: Cleave gates `UnpaidAltOnly` vs
/// `PaidAltOnly` targets and auto-selects the feasible branch on an empty board.
#[test]
fn cleave_gates_unpaid_vs_paid_targets() {
    let mut w = World::new();
    let sp = w.hand(0, 0, CLEAVE);
    let d = w.until_cast();
    let d = w.pick(&d, hand_code(sp));
    assert_eq!(
        (d.topic, w.target_args(&d)),
        (Topic::Target, vec![0, 1, 2, 3])
    );
    let d = w.pick(&d, code(class::CHOOSE, 1));
    let _ = w.pass_all(d);
    assert_eq!(w.g.seats[1].life, 37);

    let mut w = World::new();
    let c = w.board(1, &[BEAR])[0];
    let sp = w.hand(0, 0, CLEAVE);
    let d = w.until_cast();
    let d = w.pick(&d, hand_code(sp));
    assert_eq!(d.topic, Topic::Announce);
    let d = w.pick(&d, code(class::CHOOSE, 0));
    assert_eq!(
        (d.topic, w.target_args(&d)),
        (Topic::Target, vec![16 + u32::from(c.slot)])
    );
    let d = w.pick(&d, code(class::CHOOSE, 16 + u32::from(c.slot)));
    let _ = w.pass_all(d);
    assert_eq!(w.g.seats[0].life, 39);
}
