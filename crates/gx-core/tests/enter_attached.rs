//! Non-interactive host attachment on battlefield entry (CR 111.1, 303.4g-i,
//! 301.5e, 400.7, 608.2b, 702.16c).

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::{Env, StoreRng};
use gx_core::exec::{Context, Exec, Routine, Work as ExecWork};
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
    fn bf_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)).len()
    }
    fn slot(&mut self, s: usize) -> (u8, u16, u32) {
        let sl = self.g.regions().slots[s];
        (sl.zone, sl.card, sl.attached)
    }
    fn run(&mut self, text: &str, regs: &[u32], dead: u8) -> (u32, [u32; 8], u8) {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).unwrap();
        let (prog, mut srng, mut rng) = (Prog, StoreRng, StoreRng);
        let mut env = Env::new(&mut srng, &prog, &mut *self.s);
        let mut ex = Exec::new(Context::seats(0, 0), ExecWork::from_env(&mut env));
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.regs.dead = dead;
        let rt = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let done = ex
            .run::<Full, _, _, _>(&mut *self.g, &mut *self.d, &mut (), &mut rng, &rt, 200)
            .unwrap();
        (done.batches, ex.regs.r, ex.regs.dead)
    }
    fn make(&mut self, c: u16, host: u32, dead: u8) -> (usize, u8) {
        let op = format!(
            "BATCH_OPEN\nCREATE_TOKEN r1, #{c}, ctx.controller\nATTACH_TO r1, r0\nBATCH_CLOSE\nRET"
        );
        let (_, r, d) = self.run(&op, &[host], dead);
        (usize::from(ObjRef::from_u32(r[1]).slot), d)
    }
}

#[test]
fn create_token_attached_live_departed_and_illegal() {
    let (mut w, bf, gy) = (W::new(), zone::battlefield(4), zone::graveyard(0));
    let host = w.place(0, 0, CARD_HOST, bf);
    let (s, dead) = w.make(AURA, host.to_u32(), 0);
    assert!(dead & 2 == 0 && w.slot(s) == (bf, AURA, host.to_u32()));

    // Two Aura tokens created attached in one batch.
    let two = format!(
        "BATCH_OPEN\nCREATE_TOKEN r1, #{AURA}, ctx.controller\nATTACH_TO r1, r0\nCREATE_TOKEN r1, #{AURA}, ctx.controller\nATTACH_TO r1, r0\nBATCH_CLOSE\nRET"
    );
    assert_eq!((w.run(&two, &[host.to_u32()], 0).0, w.bf_len()), (1, 4));

    // Departed host (CR 400.7) and dead register (CR 608.2b) -> not created.
    w.mv(host, gy);
    let (_, d1) = w.make(AURA, host.to_u32(), 0);
    let (_, d2) = w.make(AURA, 0, 1);
    assert!(w.bf_len() == 3 && d1 & 2 != 0 && d2 & 2 != 0);

    // Illegal hosts: artifact, opponent's creature, protection from red (CR 303.4g/i, 702.16c).
    let (art, opp, prot) = (
        w.place(10, 0, CARD_RELIC, bf),
        w.place(11, 1, CARD_HOST, bf),
        w.place(12, 0, PROT_RED, bf),
    );
    for (c, h) in [(AURA, art), (AURA_YOUR, opp), (AURA_RED, prot)] {
        let (_, d) = w.make(c, h.to_u32(), 0);
        assert!(w.bf_len() == 6 && d & 2 != 0);
    }
}

#[test]
fn create_token_non_aura_equipment_and_put_attached() {
    let (mut w, bf, gy) = (W::new(), zone::battlefield(4), zone::graveyard(0));
    let (stk, none) = (zone::stack(4), ObjRef::NONE.to_u32());
    let (host, art) = (w.place(0, 0, CARD_HOST, bf), w.place(1, 0, CARD_RELIC, bf));
    let (s1, _) = w.make(CARD_HOST, host.to_u32(), 0);
    let (s2, _) = w.make(EQUIP, host.to_u32(), 0);
    let (s3, _) = w.make(EQUIP, art.to_u32(), 0);
    assert_eq!(
        (w.slot(s1).2, w.slot(s2).2, w.slot(s3).2),
        (none, host.to_u32(), none)
    );

    let (ok, bad, gone, on_stk) = (
        w.place(10, 0, AURA, gy),
        w.place(11, 0, AURA, gy),
        w.place(12, 0, AURA, gy),
        w.place(13, 0, AURA, stk),
    );
    let op = "PUT_ATTACHED r0, ctx.controller, r1\nRET";
    w.run(op, &[ok.to_u32(), host.to_u32()], 0);
    assert_eq!(w.slot(10), (bf, AURA, host.to_u32()));
    w.run(op, &[bad.to_u32(), art.to_u32()], 0);
    w.mv(host, gy);
    w.run(op, &[gone.to_u32(), host.to_u32()], 0);
    w.run(op, &[on_stk.to_u32(), host.to_u32()], 0);
    assert_eq!((w.slot(11).0, w.slot(12).0, w.slot(13).0), (gy, gy, gy));
}
