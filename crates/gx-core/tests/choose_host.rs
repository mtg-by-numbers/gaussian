//! The pick list of a compiled `Effect::AttachToChosen` (CR 608.2d, 701.3a, 115.10):
//! one `CHOOSE_OBJS` of exactly one land for the named seat, any controller's, no
//! yes or no first (the control layer poses no question when no land is a
//! candidate).

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::{Env, StoreRng};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work as ExecWork};
use gx_prog::op::assemble;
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
    fn run(&mut self, text: &str) -> Result<u32, ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).unwrap();
        let (prog, mut srng, mut rng) = (Prog, StoreRng, StoreRng);
        let mut env = Env::new(&mut srng, &prog, &mut *self.s);
        let mut ex = Exec::new(Context::seats(0, 0), ExecWork::from_env(&mut env));
        // The chooser's seat, as the compiled routine reads it from a register.
        ex.regs.r[1] = 1;
        let rt = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        ex.run::<Full, _, _, _>(&mut *self.g, &mut *self.d, &mut (), &mut rng, &rt, 200)
            .map(|d| d.batches)
    }
}

/// The routine `AttachToChosen { what: Source, player, set: lands }` compiles to,
/// with the chooser's seat spelled as `seat`.
fn routine(seat: &str) -> String {
    format!(
        "ADD r2, {seat}, #64768\nCHOOSE_OBJS r3, #0, r2\nFOR_EACH_IN r0, s0, #5\nATTACH_TO ctx.self, r0\nNEXT #2\nRET"
    )
}

#[test]
fn another_seat_gets_one_pick_list() {
    let (mut w, bf) = (W::new(), zone::battlefield(4));
    // A land of the other seat: one pick list for that seat, exactly one pick.
    let _land = w.place(0, 1, CARD_LAND, bf);
    let got = w.run(&routine("r1"));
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
