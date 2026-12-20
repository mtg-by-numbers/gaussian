//! `RUN_WORD` (CR 601.2c, 107.3, 115.1d, 608.2b): the picks of a variable target word
//! read from the stack object's targets run, past eight places.
//!
//! Each test puts an ability on the stack with a run of one fixed place and its
//! picks, runs `RUN_WORD s0, #1` with `ctx.x = x` inside a synthetic `Resolve` frame
//! and reads set register `s0` back.

gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, assemble};
use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, RESOLVE_KIND, RESOLVE_OBJ, frame_bytes, frame_set, set_tail,
};
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const ROUTINE: u16 = 100;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn subtypes(&self, _: u16, _: u8) -> Subtypes {
        [0; SUBTYPE_CELLS]
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&[FILL; 20]; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn land(&mut self) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Top);
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(FILL));
            cx.emit_with(&ev, &[]).unwrap()
        })
    }

    /// Runs `RUN_WORD s0, #1` for an ability whose run is `entries` with `x`
    /// announced; the slots the set holds after it, in order.
    fn run(&mut self, entries: &[ObjRef], x: u32) -> Vec<usize> {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("RUN_WORD s0, #1\nRET", &mut ops).unwrap();
        let source = self.land();
        let slot = self.next;
        self.next += 1;
        let stack_obj = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::PushAbility, b)
                .with_seat(0)
                .with_a(slot)
                .with_b(source.to_u32())
                .with_c(u32::from(ROUTINE));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let count = entries.len() as u8;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (i, e) in entries.iter().enumerate() {
                let ev = Event::new(K::StackWord, b)
                    .with_a(stack_obj.to_u32())
                    .with_b(e.to_u32())
                    .with_c(stack_word::c(stack_word::TARGETS, i as u8, count));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
        let set_len = self.g.slots.len() / 8;
        let size = FrameResolve::SIZE + set_tail::SETS + set_len;
        let tail = self.with(|cx| {
            let b = cx.batch().unwrap();
            let push = Event::new(K::FramePush, b)
                .with_a(NO_BODY)
                .with_c(frame_bytes(RESOLVE_KIND, size, 0));
            cx.emit_with(&push, &[]).unwrap();
            let top = usize::from(cx.g.control.top);
            let obj_ev = Event::new(K::FrameSet, b)
                .with_b(stack_obj.to_u32())
                .with_a(0)
                .with_c(frame_set((top + RESOLVE_OBJ) as u16, 4));
            cx.emit_with(&obj_ev, &[]).unwrap();
            let tail = top + FrameResolve::SIZE;
            let hdr: u64 = 1u64 | (u64::from(COLLECT_NONE) << (8 * set_tail::COLLECT));
            let hdr_ev = Event::new(K::FrameSet, b)
                .with_b(hdr as u32)
                .with_a((hdr >> 32) as u32)
                .with_c(frame_set(tail as u16, 8));
            cx.emit_with(&hdr_ev, &[]).unwrap();
            tail
        });
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut ctx = Context::seats(0, self.g.turn_plan.active);
        ctx.slots[OpCtx::Source as usize] = stack_obj.to_u32();
        ctx.slots[OpCtx::X as usize] = x;
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 16];
        {
            let mut ex = Exec::new(
                ctx,
                Work {
                    staged: &mut staged,
                    payload: &mut payload,
                    derive: PullCx::new(&Book, &mut *self.x),
                },
            );
            ex.sets = Some(tail as u16);
            ex.run::<J, (), St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut (),
                &mut StoreRng,
                &routine,
                1000,
            )
            .unwrap();
        }
        let base = tail + set_tail::SETS;
        (0..set_len * 64)
            .filter(|&s| {
                let at = base + (s / 64) * 8;
                let w = u64::from_le_bytes(self.g.frames[at..at + 8].try_into().unwrap());
                w >> (s % 64) & 1 != 0
            })
            .collect()
    }
}

/// CR 601.2c, 107.3: nine picks, one past the old cap of eight places, all land in the set.
#[test]
fn nine_picks_are_read_past_eight_places() {
    let mut w = World::new();
    let fixed = w.land();
    let picks: Vec<ObjRef> = (0..9).map(|_| w.land()).collect();
    let mut entries = vec![fixed];
    entries.extend(&picks);
    let got = w.run(&entries, 9);
    let mut want: Vec<usize> = picks.iter().map(|o| usize::from(o.slot)).collect();
    want.sort();
    assert_eq!(got, want, "the nine picks and not the fixed place");
}

/// CR 115.1d, 601.2c: an "any number" word has no X; its picks run to the run's end,
/// and the entries `DONE` left unchosen are not picks.
#[test]
fn picks_run_to_the_end_of_the_run_with_no_x() {
    let mut w = World::new();
    let fixed = w.land();
    let picks: Vec<ObjRef> = (0..9).map(|_| w.land()).collect();
    let mut entries = vec![fixed];
    entries.extend(&picks);
    entries.extend([ObjRef::from_u32(stack_word::UNCHOSEN); 2]);
    let mut want: Vec<usize> = picks.iter().map(|o| usize::from(o.slot)).collect();
    want.sort();
    assert_eq!(w.run(&entries, 0), want);
}

/// CR 608.2b: a pick that left the battlefield is dropped from the set.
#[test]
fn a_gone_pick_is_dropped() {
    let mut w = World::new();
    let fixed = w.land();
    let a = w.land();
    let ghost = ObjRef {
        slot: 900,
        incarnation: 3,
    };
    let got = w.run(&[fixed, a, ghost], 2);
    assert_eq!(got, vec![usize::from(a.slot)]);
}
