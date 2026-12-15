//! The pick list of a compiled `Effect::AttachToChosen` (CR 608.2d, 701.3a, 115.10):
//! one `CHOOSE_OBJS` of exactly one land for the named seat, any controller's, no
//! yes or no first (the control layer poses no question when no land is a
//! candidate).

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::choose::{self, kind};
use gx_core::control::{Env, StoreRng};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work as ExecWork};
use gx_prog::op::{assemble, choose_hand, choose_objs};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::enchant;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::chars;

const CARD_LAND: u16 = 8;
const CARD_HOST: u16 = 1;
const CARD_RELIC: u16 = 2;
const AURA: u16 = 3;
const AURA_YOUR: u16 = 4;
const AURA_RED: u16 = 5;
const PROT_RED: u16 = 6;
const EQUIP: u16 = 7;

struct Prog;
impl Program for Prog {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        match c {
            CARD_HOST | PROT_RED => {
                (f.types, f.power, f.toughness) = (types::CREATURE, 2, 2);
                if c == PROT_RED {
                    (f.keywords, f.protection) = (chars::kw::PROTECTION, 1 << 3);
                }
            }
            CARD_LAND => f.types = types::LAND,
            CARD_RELIC | EQUIP => {
                f.types = types::ARTIFACT;
                f.attach = if c == EQUIP { attach::EQUIPMENT } else { 0 };
            }
            AURA | AURA_YOUR | AURA_RED => {
                (f.types, f.attach, f.enchant) =
                    (types::ENCHANTMENT, attach::AURA, types::CREATURE);
                f.colours = if c == AURA_RED { 1 << 3 } else { 0 };
            }
            _ => {}
        }
        f
    }
    fn enchant_controller(&self, c: u16, _: u8) -> u8 {
        if c == AURA_YOUR {
            enchant::YOU
        } else {
            enchant::ANY
        }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
}

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    s: Box<Scratch>,
}

impl W {
    fn new() -> Self {
        let mut g = Box::new(n4::Store::EMPTY);
        let mut d = Box::new(n4::Derived::ZERO);
        let ev = Event::new(K::GameSetup, 1).with_c(2).with_b(20);
        emit::<Full, _, _>(&mut *g, &mut *d, &mut (), &ev.with_seat(0), &[]).unwrap();
        Self {
            g,
            d,
            s: Box::new(Scratch::ZERO),
        }
    }
    fn mv(&mut self, obj: ObjRef, dest: u8) {
        let ev = Event::zone_move(2, obj.to_u32(), pack_dest(dest, Pos::Top), Cause::Effect);
        emit::<Full, _, _>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap();
    }
    fn place(&mut self, slot: u16, owner: u8, card: u16, dest: u8) -> ObjRef {
        let hand = zone::hand(usize::from(owner));
        let mut r = self.g.regions();
        let sl = &mut r.slots[usize::from(slot)];
        (sl.card, sl.incarnation) = (card, 1);
        sl.set_owner(owner);
        sl.set_controller(owner);
        r.header.slot_high = r.header.slot_high.max(slot + 1);
        r.parts()
            .move_slot(slot, zone::NONE, hand, Pos::Top)
            .unwrap();
        let o = ObjRef {
            slot,
            incarnation: self.g.regions().slots[usize::from(slot)].incarnation,
        };
        self.mv(o, dest);
        ObjRef {
            slot,
            incarnation: self.g.regions().slots[usize::from(slot)].incarnation,
        }
    }
    fn run(&mut self, text: &str, consts: &[u32]) -> Result<u32, ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).unwrap();
        let (prog, mut srng, mut rng) = (Prog, StoreRng, StoreRng);
        let mut env = Env::new(&mut srng, &prog, &mut *self.s);
        let mut ex = Exec::new(Context::seats(0, 0), ExecWork::from_env(&mut env));
        // The chooser's seat, as the compiled routine reads it from a register.
        ex.regs.r[1] = 1;
        let rt = Routine {
            ops: &ops[..n + 1],
            consts,
        };
        ex.run::<Full, _, _, _>(&mut *self.g, &mut *self.d, &mut (), &mut rng, &rt, 200)
            .map(|d| d.batches)
    }
}

/// The routine `AttachToChosen { what: Source, player, set: lands }` compiles to,
/// with the chooser's seat spelled as `seat`.
fn routine(seat: &str) -> String {
    format!(
        "ADD r2, {seat}, k0\nCHOOSE_OBJS r3, #0, r2\nFOR_EACH_IN r0, s0, #5\nATTACH_TO ctx.self, r0\nNEXT #2\nRET"
    )
}

#[test]
fn another_seat_gets_one_pick_list() {
    let (mut w, bf) = (W::new(), zone::battlefield(4));
    // A land of the other seat: one pick list for that seat, exactly one pick.
    let _land = w.place(0, 1, CARD_LAND, bf);
    let got = w.run(&routine("r1"), &[choose_objs::pack(1, 1, choose_objs::PLAIN)]);
    assert!(
        matches!(
            got,
            Err(ExecError::Choose {
                seat: 1,
                min: 1,
                max: 1,
                reg: 3,
                ..
            })
        ),
        "{got:?}"
    );
}

#[test]
fn choose_objs_and_hand_bounds_and_clamping() {
    use core::mem::offset_of;
    use gx_state::store::d04_control_stack::{FrameChoose, FrameHeader};

    let mut w = W::new();
    let run_objs = |w: &mut W, word: u32| w.run("ADD r2, ctx.controller, k0\nCHOOSE_OBJS r3, #0, r2\nRET", &[word]);
    let kind_of = |w: &mut W, word: u32| match run_objs(w, word) {
        Err(ExecError::Choose { kind, min, max, .. }) => (kind, min, max),
        other => panic!("{other:?}"),
    };
    let (k_plain, lo, hi) = kind_of(&mut w, choose_objs::pack(0, 254, choose_objs::PLAIN));
    let (k_src, _, _) = kind_of(&mut w, choose_objs::pack(1, 1, choose_objs::SOURCE));
    assert_ne!(k_plain, k_src);
    assert_eq!((lo, hi), (0, 254));
    assert_eq!(kind_of(&mut w, choose_objs::pack(0, u8::MAX, choose_objs::PLAIN)), (k_plain, 0, 255));
    assert_eq!(run_objs(&mut w, choose_objs::pack(0, 0, choose_objs::PLAIN)), Ok(0));
    let hand_zero = &[choose_hand::pack(0, 0, choose_hand::HAND)];
    assert_eq!(w.run("ADD r2, ctx.controller, k0\nCHOOSE_HAND r0, #0, r2\nRET", hand_zero), Ok(0));

    let mut buf = [0u8; 64];
    let sz = FrameChoose::SIZE as u16;
    buf[offset_of!(FrameHeader, kind)] = gx_core::control::FrameKind::Choose as u8;
    buf[offset_of!(FrameHeader, size)..offset_of!(FrameHeader, size) + 2].copy_from_slice(&sz.to_le_bytes());
    let set = |b: &mut [u8], ck, min, max, p| {
        (b[offset_of!(FrameChoose, ckind)], b[offset_of!(FrameChoose, min)], b[offset_of!(FrameChoose, max)], b[offset_of!(FrameChoose, picked)]) = (ck, min, max, p);
    };
    set(&mut buf, kind::OBJECT | choose::MIXED, 3, 3, 0);
    assert_eq!(choose::bounds(&buf, sz, 0, 2), Some((2, 2)));
    set(&mut buf, kind::OBJECT | choose::MIXED, 3, 3, 1);
    assert_eq!(choose::bounds(&buf, sz, 0, 1), Some((1, 1)));
    set(&mut buf, kind::OBJECT | choose::MIXED, 0, u8::MAX, 0);
    assert_eq!(choose::bounds(&buf, sz, 0, 4), Some((0, 4)));
    for ck in [kind::FLOW, kind::YES_NO, kind::NAME, kind::OPTION, kind::PAY] {
        set(&mut buf, ck, 1, 1, 0);
        assert_eq!(choose::bounds(&buf, sz, 0, 5), None);
    }
}
