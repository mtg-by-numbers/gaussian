//! All-zone counted P/T CDAs during cast listing under power-based cost
//! modifiers (CR 604.3, 613.4a, 601.2f). Invented cards only:
//!
//! - "Stub Star Beast": `{4}{G}` creature with printed `(0, 0)` and an
//!   all-zone counted P/T CDA setting P/T to the number of lands you control.
//! - "Stub Big Patron": creature spells you cast with power >= 4 cost `{2}` less.
//! - "Stub Small Patron": creature spells you cast with power <= 2 cost `{2}` less.
//! - "Stub Quiet Plot": a land with no mana ability (so mana comes strictly
//!   from the pool).
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, LAND};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Flow, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::costmod::{CostMod, flag as cm_flag};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{GENERIC, Pips, Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, layer, zone_bit,
};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const STAR_BEAST: u16 = 2;
const BIG_PATRON: u16 = 3;
const SMALL_PATRON: u16 = 4;
const QUIET_PLOT: u16 = 5;

const STAR_ROUTINE: u16 = 102;
const CDA_ROUTINE: u16 = 200;

const DECK: [u16; 20] = [FILL; 20];

fn pips(g: u8, generic: u8) -> Pips {
    let mut p = [0u8; 8];
    p[4] = g;
    p[GENERIC] = generic;
    p
}

fn creature_power_filter(op: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    let m = u128::from(CREATURE) << sig::TYPES;
    f.clauses[0] = Clause {
        mask: m,
        want: m,
        patch: patch::NONE,
    };
    f.n = 1;
    f.atoms[0] = Atom {
        kind: atom::POWER,
        cmp: op,
        value,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct Book {
    ret: [Instr; 2],
    cda: [Static; 1],
    big_mod: [CostMod; 1],
    small_mod: [CostMod; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        Self {
            ret,
            cda: [Static {
                routine: CDA_ROUTINE,
                parts: 1,
                zones: zone_bit::ALL,
            }],
            big_mod: [CostMod {
                flags: cm_flag::YOU,
                pips: pips(0, 2),
                filter: creature_power_filter(cmp::GE, 4),
                ..CostMod::NONE
            }],
            small_mod: [CostMod {
                flags: cm_flag::YOU,
                pips: pips(0, 2),
                filter: creature_power_filter(cmp::LE, 2),
                ..CostMod::NONE
            }],
        }
    }

    fn star_spell(&self) -> Spell<'_> {
        Spell {
            cost: pips(1, 4),
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: STAR_ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            STAR_BEAST | BIG_PATRON | SMALL_PATRON => CREATURE,
            QUIET_PLOT => LAND,
            _ => 0,
        };
        let (power, toughness) = match card {
            BIG_PATRON | SMALL_PATRON => (2, 2),
            _ => (0, 0),
        };
        Face {
            types,
            power,
            toughness,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == STAR_BEAST { &self.cda } else { &[] }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == CDA_ROUTINE && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L7A,
            op: CeOp::SetPtCount,
            // Count lands you control (low 16 = LAND, bits 16..18 = 1 for You).
            arg: u64::from(LAND) | (1 << 16),
            p: 1,
            t: 1,
            from_regs: false,
            cda: true,
            filter: CeFilter::SELF,
        })
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == STAR_BEAST).then(|| self.star_spell())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == STAR_ROUTINE).then(|| self.star_spell())
    }

    fn has_cost_mods(&self) -> bool {
        true
    }

    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        match card {
            BIG_PATRON => &self.big_mod,
            SMALL_PATRON => &self.small_mod,
            _ => &[],
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

fn in_hand(seat: u8, k: u32) -> u32 {
    480 + 10 * u32::from(seat) + k
}

impl World {
    fn new(patron: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        // Seat 0 controls 5 lands (so Star Beast is 5/5 in hand) plus `patron`,
        // and holds Star Beast in hand.
        for k in 0..5u32 {
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let o = w.create(at(0, k), to, QUIET_PLOT, 0);
            w.g.slots[usize::from(o)].set_controller(0);
        }
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let o = w.create(at(0, 5), to, patron, 0);
        w.g.slots[usize::from(o)].set_controller(0);

        let hand = pack_dest(zone::hand(0), Pos::Bottom);
        w.create(in_hand(0, 0), hand, STAR_BEAST, 0);
        w
    }

    fn create(&mut self, slot: u32, to: u32, card: u16, seat: u8) -> u16 {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap().slot
        })
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn add_mana(&mut self, seat: u8, ty: u8, n: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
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

    fn main_priority_seat0(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("expected decision, got {o:?}");
            };
            if d.kind == DecisionKind::Priority
                && d.seat == 0
                && self.g.header.seat_fields[2] == 0
                && self.g.turn_plan.cursor == step_id::MAIN1
            {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no main1 priority for seat 0");
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn find_code(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }

    fn pool_units(&self, seat: u8) -> u32 {
        (0..mana::CELLS)
            .map(|i| {
                u32::from(mana::count(mana::cell(
                    &self.g.seats[usize::from(seat)].mana_pool,
                    i,
                )))
            })
            .sum()
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
}

/// CR 604.3, 613.4a, 601.2f: a `{4}{G}` creature with printed `(0, 0)` whose
/// all-zone counted P/T CDA evaluates to `5/5` in hand receives a "power >= 4
/// costs `{2}` less" reduction during cast listing and casts for `{2}{G}`.
#[test]
fn counted_cda_power_ge_4_is_listed_and_casts_with_reduction() {
    let mut w = World::new(BIG_PATRON);
    let d = w.main_priority_seat0();
    w.add_mana(0, 5, 2); // {2}
    w.add_mana(0, 4, 1); // {G}
    // Sanity-check that chars derives 5/5 in hand from the all-zone counted CDA.
    let pt = w.with(|cx| {
        use gx_view::derive::{Buffer, ViewId};
        cx.pull(ViewId::Chars).unwrap();
        let e = gx_view::chars::get(&cx.d.view(), in_hand(0, 0) as usize).unwrap();
        (e.power, e.toughness)
    });
    assert_eq!(pt, (5, 5), "CDA must derive 5/5 in hand");
    let armed = gx_alloc::check::arm();
    // Re-read the priority decision's live legal list now that {2}{G} is in the pool.
    let want = code(class::CAST, cast::operand(in_hand(0, 0) as u16, 0, 0));
    let mut out = [0u32; 16];
    let n = w.with(|cx| {
        let mut sink = legal::Sink::all(&mut out);
        cast::list(cx, 0, &mut sink);
        sink.count() as usize
    });
    assert!(
        out[..n].contains(&want),
        "5/5 CDA creature must be listed under power >= 4 reduction with {{2}}{{G}}"
    );
    // Cast it cleanly via priority: advance a fresh game with mana added before main1,
    // or directly begin the cast from priority frame.
    let _ = d;
    assert_eq!(armed.disarm(), 0);

    // Also verify end-to-end cast from priority when `{2}{G}` is available at Main 1.
    let mut w2 = World::new(BIG_PATRON);
    let _d2 = w2.main_priority_seat0();
    w2.add_mana(0, 5, 2);
    w2.add_mana(0, 4, 1);
    let armed = gx_alloc::check::arm();
    let arg = cast::operand(in_hand(0, 0) as u16, 0, 0);
    w2.with(|cx| {
        cast::begin(cx, 0, arg).unwrap();
        while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
            assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
        }
    });
    assert_eq!((w2.stack_len(), w2.pool_units(0)), (1, 0));
    assert_eq!(armed.disarm(), 0);
}

/// CR 604.3, 613.4a, 601.2f: the same `5/5` CDA creature in hand must NOT be
/// listed under a "power <= 2 costs `{2}` less" modifier when only `{2}{G}` is
/// available (printed `(0, 0)` must not fool `face_candidate`).
#[test]
fn counted_cda_power_le_2_is_not_falsely_listed_with_reduction() {
    let mut w = World::new(SMALL_PATRON);
    let d = w.main_priority_seat0();
    w.add_mana(0, 5, 2); // {2}
    w.add_mana(0, 4, 1); // {G}
    let armed = gx_alloc::check::arm();
    let want = code(class::CAST, cast::operand(in_hand(0, 0) as u16, 0, 0));
    let mut out = [0u32; 16];
    let n = w.with(|cx| {
        let mut sink = legal::Sink::all(&mut out);
        cast::list(cx, 0, &mut sink);
        sink.count() as usize
    });
    assert!(
        !out[..n].contains(&want),
        "5/5 CDA creature must NOT be listed under power <= 2 reduction with {{2}}{{G}}"
    );
    let _ = w.find_code(&d, want);
    assert_eq!(armed.disarm(), 0);
}
