//! `MELD` op execution and meld face rules in `gx-core` (CR 701.42a-c, 713.1a,
//! 713.1c, 713.5c, 713.6, 713.7, 713.8, 712.13, 202.3c, 614.12, 614.17c).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, PLANESWALKER};
use gx_core::act::{self, Acted};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::replace::result as repl_res;
use gx_prog::enter::{Entry, flags as eflags};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_state::event::emit::{CREATE_TOKEN, face_change};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{Ask, ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, layout};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, PullCx};
use gx_view::repl_index::stub as rstub;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;
const PAIR_A: u16 = 10;
const PAIR_B: u16 = 11;
const MELDED: u16 = 12;
const OTHER_A: u16 = 13;
const OTHER_B: u16 = 14;
const OTHER_MELDED: u16 = 15;
const NORMAL: u16 = 16;
const DFC: u16 = 17;
const PW_A: u16 = 18;
const PW_B: u16 = 19;
const PW_MELDED: u16 = 20;

struct MeldBook;
impl Program for MeldBook {
    fn face(&self, card: u16, face: u8) -> Face {
        let mk = |types, power, toughness, name, mana_value, keywords| Face {
            types, power, toughness, name, mana_value, keywords, ..Face::default()
        };
        match (card, face) {
            (PAIR_A, 0) => mk(CREATURE, 3, 2, 101, 3, 0),
            (PAIR_A, 1) => mk(CREATURE, 9, 9, 199, 0, 0),
            (PAIR_B, 0) => mk(CREATURE, 2, 1, 102, 2, 0),
            (MELDED, 0) => mk(CREATURE, 9, 10, 103, 0, kw::FLYING | kw::LIFELINK),
            (MELDED, 1) => mk(CREATURE, 1, 1, 198, 0, 0),
            (OTHER_A, 0) => mk(CREATURE, 1, 1, 104, 1, 0),
            (OTHER_B, 0) => mk(CREATURE, 1, 1, 105, 1, 0),
            (OTHER_MELDED, 0) => mk(CREATURE, 4, 4, 106, 0, 0),
            (NORMAL, 0) => mk(CREATURE, 2, 2, 107, 2, 0),
            (DFC, 0) => mk(CREATURE, 2, 2, 108, 2, 0),
            (DFC, 1) => mk(CREATURE, 4, 4, 109, 0, 0),
            (PW_A, 0) => mk(CREATURE, 2, 4, 110, 3, 0),
            (PW_B, 0) => mk(ARTIFACT, 0, 0, 111, 5, 0),
            (PW_MELDED, 0) => mk(PLANESWALKER, 0, 0, 112, 0, 0),
            _ => Face::default(),
        }
    }
    fn layout(&self, card: u16) -> u8 {
        match card {
            PAIR_A | PAIR_B | MELDED | OTHER_A | OTHER_B | OTHER_MELDED | PW_A | PW_B
            | PW_MELDED => layout::MELD,
            DFC => layout::TRANSFORMING,
            _ => layout::NORMAL,
        }
    }
    fn meld_pair(&self, card: u16) -> Option<(u16, u16)> {
        match card {
            PAIR_A => Some((PAIR_B, MELDED)),
            PAIR_B => Some((PAIR_A, MELDED)),
            OTHER_A => Some((OTHER_B, OTHER_MELDED)),
            OTHER_B => Some((OTHER_A, OTHER_MELDED)),
            PW_A => Some((PW_B, PW_MELDED)),
            PW_B => Some((PW_A, PW_MELDED)),
            _ => None,
        }
    }
    fn has_entries(&self) -> bool { true }
    fn entry(&self, card: u16, face: u8) -> Entry {
        match (card, face) {
            (PW_MELDED, 0) => Entry {
                flags: eflags::TAPPED,
                counters: [(counter::LOYALTY, 7), (0, 0)],
                ..Entry::NONE
            },
            (PW_A, 0) => Entry { counters: [(counter::PLUS_ONE, 2), (0, 0)], ..Entry::NONE },
            _ => Entry::NONE,
        }
    }
}

struct Log(Vec<Event>);
impl FullLog for Log {
    fn append(&mut self, ev: &Event) { self.0.push(*ev); }
    fn mark(&self) -> FullMark { FullMark::ZERO }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> { Ok(()) }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> { Ok(()) }
}

struct NoChance;
impl ChanceSource for NoChance {
    const FLAG: SourceFlag = SourceFlag::Rng;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::Exhausted { draw: 0, expected: Ask::chance(Purpose::Coin, 0) })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> { Ok(()) }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Log,
    slot: u16,
}

impl W {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        Self {
            g, d: Box::new(Dv::ZERO), x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Log(Vec::with_capacity(32)), slot: 0,
        }
    }
    fn put(&mut self, card: u16, owner: u8, z: u8, flags: u8) -> ObjRef {
        let a = u32::from(self.slot) | u32::from(card) << 16;
        self.slot += 1;
        let ev = Event::zone_move(0, a, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24)
            .with_flags(flags);
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut Log(Vec::new()), &ev, &[]).unwrap()
    }
    fn seg(&self, z: u8) -> &[u16] {
        zone::segment(&self.g.order, &self.g.zones, &n4::ZONE_HEADER_IDX, z)
    }
    fn run(&mut self, src: &str, regs: &[u32], ctl: u8) -> ([u32; 8], u8) {
        let (mut ops, mut staged, mut payload) = ([Op::ZERO; 16], [Event::ZERO; 32], [0u16; 32]);
        let n = assemble(&format!("{src}\nRET"), &mut ops).unwrap();
        let mut ctx = Context::default();
        ctx.slots[gx_prog::op::Ctx::Controller as usize] = u32::from(ctl);
        let work = Work {
            derive: PullCx::new(&MeldBook, &mut *self.x), staged: &mut staged, payload: &mut payload,
        };
        let mut ex = Exec::new(ctx, work);
        for (i, &v) in regs.iter().enumerate() { ex.regs.r[i] = v; }
        let (rt, mut ch) = (Routine { ops: &ops[..n], consts: &[] }, NoChance);
        let armed = gx_alloc::check::arm();
        ex.run::<Full, Log, St, NoChance>(&mut self.g, &mut self.d, &mut self.log, &mut ch, &rt, 64).unwrap();
        assert_eq!(armed.disarm(), 0, "Exec::run must not allocate");
        (ex.regs.r, ex.regs.dead)
    }
    fn act_evs(&mut self, evs: &[Event]) -> Acted {
        let mut pcx = PullCx::new(&MeldBook, &mut *self.x);
        act::act::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &mut pcx, evs, &[], &[]).unwrap()
    }
}

#[test]
fn meld_exiles_and_enters_as_single_melded_pile() {
    let mut w = W::new();
    let (bf, ex, gy) = (zone::battlefield(N), zone::exile(N), zone::graveyard(0));
    let (a, b) = (w.put(PAIR_A, 0, bf, 0), w.put(PAIR_B, 0, bf, 0));
    w.g.slots[b.slot as usize].cmdr = 1; // CR 903.3c: partner commander inherited
    let (regs, dead) = w.run("MELD r0, r1, #12", &[a.to_u32(), b.to_u32()], 0);
    assert!((dead & 1 == 0) && (dead & 2 != 0) && w.seg(bf).len() == 1 && w.seg(ex).is_empty());
    let m = ObjRef::from_u32(regs[0]);
    let sl = w.g.slots[m.slot as usize];
    assert_eq!((sl.card, sl.face, sl.pile, sl.cmdr & 3), (MELDED, 0, 1, 1));
    chars::pull(&*w.g, &mut *w.d, &MeldBook, &mut *w.x).unwrap();
    let e = chars::get(&w.d.view(), usize::from(m.slot)).unwrap();
    assert_eq!((e.name, e.power, e.toughness, e.mana_value), (103, 9, 10, 5));
    assert_eq!(chars::keywords(&e), kw::FLYING | kw::LIFELINK);
    w.run("DESTROY r0", &[m.to_u32()], 0);
    let gseg = w.seg(gy);
    assert_eq!((gseg.len(), w.g.slots[gseg[0] as usize].card, w.g.slots[gseg[1] as usize].card), (2, PAIR_A, PAIR_B));
}

#[test]
fn meld_rejects_non_physical_unowned_or_mismatched_pairs() {
    let (bf, ex) = (zone::battlefield(N), zone::exile(N));
    for (card_b, flags_b) in [(PAIR_B, CREATE_TOKEN), (NORMAL, 0), (OTHER_A, 0), (PAIR_A, 0)] {
        let mut w = W::new();
        let (a, b) = (w.put(PAIR_A, 0, bf, 0), w.put(card_b, 0, bf, flags_b));
        let (_, dead) = w.run("MELD r0, r1, #12", &[a.to_u32(), b.to_u32()], 0);
        assert_eq!((dead & 3, w.seg(bf).len(), w.seg(ex).len()), (3, 0, 2));
    }
    for (own_b, ctl_b, same, phased) in [(1, 0, false, false), (0, 1, false, false), (0, 0, true, false), (0, 0, false, true)] {
        let mut w = W::new();
        let (a, b) = (w.put(PAIR_A, 0, bf, 0), w.put(PAIR_B, own_b, bf, 0));
        w.g.slots[b.slot as usize].set_controller(ctl_b);
        if phased { w.g.slots[b.slot as usize].status |= status::PHASED_OUT; }
        w.run("MELD r0, r1, #12", &[a.to_u32(), if same { a } else { b }.to_u32()], 0);
        assert_eq!((w.seg(bf).len(), w.seg(ex).len()), (2, 0));
    }
}

#[test]
fn meld_entering_modifiers_exile_entry_and_replacement_drop() {
    let (bf, ex) = (zone::battlefield(N), zone::exile(N));
    let mut w = W::new();
    let (a, b) = (w.put(PW_A, 0, ex, 0), w.put(PW_B, 0, ex, 0));
    let src = format!("MELD r0, r1, #{PW_MELDED}\nCOUNT_COUNTERS r2, r0, #{}\nCOUNT_COUNTERS r3, r0, #{}", counter::LOYALTY, counter::PLUS_ONE);
    let (regs, dead) = w.run(&src, &[a.to_u32(), b.to_u32()], 0);
    let sl = w.g.slots[ObjRef::from_u32(regs[0]).slot as usize];
    assert_eq!((dead & 1, sl.card, sl.pile, regs[2], regs[3]), (0, PW_MELDED, 1, 7, 0));
    assert_ne!(sl.status & status::TAPPED, 0);
    // CR 614.17c, 701.42c: CANT_ENTER drops ZoneMove{Meld}, SetFace{MELD}, and partner Cease.
    let mut w = W::new();
    w.put(rstub::CANT_ENTER, 1, bf, 0);
    let (a, b) = (w.put(PAIR_A, 0, bf, 0), w.put(PAIR_B, 0, bf, 0));
    let (_, dead) = w.run("MELD r0, r1, #12", &[a.to_u32(), b.to_u32()], 0);
    assert_eq!((dead & 3, w.seg(bf).len(), w.seg(ex).len()), (3, 1, 2));
}

#[test]
fn meld_blocks_transform_convert_and_turn_face_down() {
    let (bf, lib) = (zone::battlefield(N), zone::library(0));
    let mut w = W::new();
    let (a, b, dfc) = (w.put(PAIR_A, 0, bf, 0), w.put(PAIR_B, 0, bf, 0), w.put(DFC, 0, bf, 0));
    let (norm, in_lib) = (w.put(NORMAL, 0, bf, 0), w.put(PAIR_A, 0, lib, 0));
    let tfd = |w: &mut W, obj: ObjRef, allow: bool| {
        let Acted::Done { emitted, result, .. } = w.act_evs(&[Event::new(K::TurnFaceDown, 0).with_a(obj.to_u32())]) else { panic!("expected Done") };
        assert_eq!((emitted, result & repl_res::SKIPPED != 0), (u16::from(allow), !allow));
        assert_eq!(w.g.slots[obj.slot as usize].status & status::FACE_DOWN != 0, allow);
    };
    for code in [face_change::TRANSFORM, face_change::CONVERT] {
        w.log.0.clear();
        w.run(&format!("SET_FACE r0, #{code}, #0"), &[a.to_u32()], 0);
        assert!(w.log.0.is_empty() && w.g.slots[a.slot as usize].face == 0);
    }
    tfd(&mut w, a, false);
    tfd(&mut w, dfc, false);
    tfd(&mut w, norm, true);
    let (regs, _) = w.run("MELD r0, r1, #12", &[a.to_u32(), b.to_u32()], 0);
    let m = ObjRef::from_u32(regs[0]);
    for code in [face_change::TRANSFORM, face_change::CONVERT] {
        w.log.0.clear();
        w.run(&format!("SET_FACE r0, #{code}, #0"), &[m.to_u32()], 0);
        assert!(w.log.0.is_empty() && w.g.slots[m.slot as usize].card == MELDED);
    }
    tfd(&mut w, m, false);
    let made = ObjRef { slot: in_lib.slot, incarnation: zone::next_incarnation(in_lib.incarnation) };
    let Acted::Done { emitted, .. } = w.act_evs(&[
        Event::zone_move(0, in_lib.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect),
        Event::new(K::TurnFaceDown, 0).with_a(made.to_u32()),
    ]) else { panic!("expected Done") };
    assert!(emitted == 2 && w.g.slots[in_lib.slot as usize].status & status::FACE_DOWN != 0);
}
