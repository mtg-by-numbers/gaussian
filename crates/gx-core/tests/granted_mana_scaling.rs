//! A land granted `N` mana abilities costs one list `O(N)` calls of the
//! program's `ability_by_routine`, not `O(N^2)` (CR 113.10a, 605.1a).

gx_alloc::install!();

use core::sync::atomic::{AtomicUsize, Ordering};

use gx_compile::layout::types::{ENCHANTMENT, LAND};
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Rel, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const PLAIN: u16 = 2;
const GRANTER: u16 = 3;
/// Granted routine `GRANTED + k` adds a mana of colour `k % 5`.
const GRANTED: u16 = 100;
const BASE_SLOT: u16 = 300;
const DECK: [u16; 20] = [1; 20];

const fn word(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const WORDS: [[u32; 1]; 5] = [[word(0)], [word(1)], [word(2)], [word(3)], [word(4)]];

struct Book {
    add: [Op; 3],
    grants: u8,
    by_routine: AtomicUsize,
}

impl Book {
    fn new(grants: u8) -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { add, grants, by_routine: AtomicUsize::new(0) }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            PLAIN => LAND,
            GRANTER => ENCHANTMENT,
            _ => 0,
        };
        Face { types, ..Face::default() }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        const S: [Static; 1] = [Static { routine: 50, parts: 16, zones: 0 }];
        if card == GRANTER { &S[..] } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 50 && i < self.grants).then(|| Part {
            ext: 0,
            layer: layer::L6,
            op: PartOp::GrantActivated,
            arg: u64::from(GRANTED + u16::from(i)),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter { types_any: LAND, ctl: Rel::Any, ..Filter::default() },
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.by_routine.fetch_add(1, Ordering::Relaxed);
        let k = usize::from(r.checked_sub(GRANTED)?);
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell { ops: &self.add, consts: WORDS.get(k % 5)?, routine: r, ..Spell::EMPTY },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(grants: u8) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(grants),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup { decks: &decks, life: 20, format: 0 };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for (k, card) in [PLAIN, GRANTER].into_iter().enumerate() {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, u32::from(BASE_SLOT) + k as u32, to, Cause::Create)
                    .with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(0);
        }
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn priority(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o = step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { panic!("no decision") };
            if d.kind == DecisionKind::Priority && d.seat == 0 {
                return d;
            }
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            o = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, 0)
                .unwrap();
        }
        panic!("no seat 0 priority");
    }

    /// The codes of seat 0's priority list, and the program's
    /// `ability_by_routine` calls it took.
    fn list(&mut self, d: &Decision) -> (Vec<u32>, usize) {
        let (posing, kind) = (d.frame, d.kind);
        let armed = gx_alloc::check::arm();
        self.book.by_routine.store(0, Ordering::Relaxed);
        let n = self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::fill(cx, f, kind)
        });
        let reads = self.book.by_routine.load(Ordering::Relaxed);
        assert_eq!(armed.disarm(), 0);
        (self.x.legal[..n as usize].to_vec(), reads)
    }
}

#[test]
fn a_list_reads_granted_mana_abilities_in_line_with_their_number() {
    let mut reads = [0usize; 3];
    for (k, grants) in [4u8, 8, 16].into_iter().enumerate() {
        let mut w = World::new(grants);
        let p = w.priority();
        // Invalidate the priority listing memo populated during `priority()`
        // so `list(&p)` measures a fresh listing's program reads.
        w.d.cast_cand.fill(0);
        let (codes, r) = w.list(&p);
        reads[k] = r;
        for i in 0..grants {
            let c = code(class::MANA, operand(BASE_SLOT, i));
            assert_eq!(codes.iter().filter(|&&x| x == c).count(), 1, "ability {i} of {grants}");
        }
    }
    // Linear: twice the grants, at most 2.5 times the reads (quadratic: 4).
    assert!(reads[0] > 0, "the list asks the program for granted abilities");
    assert!(reads[1] * 2 <= reads[0] * 5, "expected O(N) reads for 4 and 8 grants: {reads:?}");
    // Past eight abilities the stored masks overflow and each walk decodes again
    // (a layout matter): more passes, still no square (quadratic: 16).
    assert!(reads[2] <= reads[0] * 8, "expected no square for 16 grants: {reads:?}");
}
