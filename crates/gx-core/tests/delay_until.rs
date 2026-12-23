//! `gx-core::exec::delay` + `LINK` + `PHASE_ALL` (CR 610.3, 610.4, 610.4a):
//! naming an exiled or phased-out object through a link so a delayed routine
//! reads it in `ctx.event_a`, returns or phases it back in, and skips untap
//! phase-in while an "until" phase-out record is live.

gx_alloc::install!();

use gx_core::act;
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, assemble, key_operand};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark, Undo};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{NoProgram, PullCx};
use gx_view::trig_index::filter;

type St = n4::Store;
type Dv = n4::Derived;

struct Count([u32; 128]);

impl FullLog for Count {
    fn append(&mut self, ev: &Event) {
        self.0[(ev.kind & 0x7f) as usize] += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

struct Never;

impl ChanceSource for Never {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Count,
    next: u16,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Count([0; 128]),
            next: 0,
        }
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(7 | (owner as u32) << 24);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count([0; 128]), &ev, &[]).unwrap()
    }

    fn run_with(
        &mut self,
        source: ObjRef,
        event_a: u32,
        text: &str,
        regs: &[u32],
    ) -> Result<(), ExecError> {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 32];
        let mut ctx = Context::seats(0, 0);
        ctx.slots[Ctx::Source as usize] = source.to_u32();
        ctx.slots[Ctx::EventA as usize] = event_a;
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, Never>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Never,
            &routine,
            100,
        );
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|_| ())
    }
}

/// CR 610.3: EXILE + LINK + DELAY records the exiled card's new ObjRef in
/// `Delayed.named`, and leaving the battlefield fires that delayed trigger
/// in look-back phase 2 carrying `named` on the pending row.
#[test]
fn link_and_delay_populates_named_and_fires_when_source_leaves() {
    let mut w = World::new();
    let src = w.bf(0);
    let victim = w.bf(1);
    let key = key_operand(K::ZoneMove as u8, true, 0);
    let flt = filter::SELF;
    let asm = format!("EXILE r0\nLINK r0, #42\nDELAY #42, #{flt}, #{key}\nRET");
    w.run_with(src, 0, &asm, &[victim.to_u32()]).unwrap();
    let exiled = ObjRef {
        slot: victim.slot,
        incarnation: w.g.slots[victim.slot as usize].incarnation,
    };
    assert_eq!(w.g.slots[victim.slot as usize].zone, zone::exile(4));
    assert_eq!(w.g.delayed[0].source, src.to_u32());
    assert_eq!(w.g.delayed[0].named, exiled.to_u32());
    assert_eq!(w.g.delayed[0].flags, 1 | 4, "once, until");

    // Destroying `src` triggers the look-back delayed record with `subject = named`.
    let die = Event::zone_move(
        0,
        src.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    let armed = gx_alloc::check::arm();
    {
        let mut pcx = PullCx::new(&NoProgram, &mut *w.x);
        act::act::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut w.log, &mut pcx, &[die], &[], &[])
            .unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.pending_free[0] & 1, 0, "delayed trigger pended");
    assert_eq!(w.g.pending[0].subject, exiled.to_u32());
    assert_ne!(w.g.delayed_free[0] & 1, 0, "once-only delayed record ended");
}

/// CR 610.3: `DELAY` consumes the link row it names. After one `LINK` per
/// object and two `DELAY`s from one source, both rows are free and each
/// delayed record names its own object.
#[test]
fn delay_consumes_its_link_row_and_each_record_names_its_own_object() {
    let mut w = World::new();
    let src = w.bf(0);
    let (a, b) = (w.bf(1), w.bf(2));
    let key = key_operand(K::ZoneMove as u8, true, 0);
    let flt = filter::SELF;
    let asm = format!(
        "EXILE r0\nLINK r0, #45\nEXILE r1\nLINK r1, #45\nDELAY #45, #{flt}, #{key}\nDELAY #45, #{flt}, #{key}\nRET"
    );
    w.run_with(src, 0, &asm, &[a.to_u32(), b.to_u32()]).unwrap();
    assert!(
        (0..w.g.links.len()).all(|i| w.g.links_free[i / 32] & (1 << (i % 32)) != 0),
        "link rows freed"
    );
    let named = |o: ObjRef| ObjRef {
        slot: o.slot,
        incarnation: w.g.slots[o.slot as usize].incarnation,
    };
    assert_eq!(w.g.delayed[0].named, named(a).to_u32());
    assert_eq!(w.g.delayed[1].named, named(b).to_u32());
}

/// CR 610.4, 610.4a: PHASE_OUT + LINK + DELAY marks the delayed record with
/// `PHASE_UNTIL` (bit 1), and PHASE_ALL on the phased-out object phases it
/// (and its indirectly phased-out attachment) back in; PHASE_ALL on
/// `ctx.event_a == 0` does nothing.
#[test]
fn phase_until_flag_and_phase_in_object_with_attachment() {
    let mut w = World::new();
    let src = w.bf(0);
    let host = w.bf(1);
    let att = w.bf(1);
    let attach = Event::new(K::Attach, 0)
        .with_a(att.to_u32())
        .with_b(host.to_u32());
    emit::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut Count([0; 128]), &attach, &[]).unwrap();

    let key = key_operand(K::ZoneMove as u8, true, 0);
    let flt = filter::SELF;
    let asm = format!("PHASE_OUT r0\nLINK r0, #43\nDELAY #43, #{flt}, #{key}\nRET");
    w.run_with(src, 0, &asm, &[host.to_u32()]).unwrap();
    assert_ne!(w.g.slots[host.slot as usize].status & status::PHASED_OUT, 0);
    assert_ne!(w.g.slots[att.slot as usize].status & status::PHASED_OUT, 0);
    assert_eq!(w.g.delayed[0].named, host.to_u32());
    assert_ne!(w.g.delayed[0].flags & 2, 0, "PHASE_UNTIL bit set");

    // `ctx.event_a == 0` must never phase out seat 0's permanents.
    w.run_with(src, 0, "PHASE_ALL ctx.event_a\nRET", &[])
        .unwrap();
    assert_eq!(w.g.slots[src.slot as usize].status & status::PHASED_OUT, 0);

    // `PHASE_ALL ctx.event_a` with the phased-out host phases both back in.
    w.run_with(src, host.to_u32(), "PHASE_ALL ctx.event_a\nRET", &[])
        .unwrap();
    assert_eq!(w.g.slots[host.slot as usize].status & status::PHASED_OUT, 0);
    assert_eq!(w.g.slots[att.slot as usize].status & status::PHASED_OUT, 0);
}

/// D6: rolling back `LINK` + `DELAY` restores the store byte-for-byte.
#[test]
fn link_and_delay_rollback_is_byte_equal() {
    let mut w = World::new();
    let src = w.bf(0);
    let victim = w.bf(1);
    let before = *w.g;
    let m = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    let key = key_operand(K::ZoneMove as u8, true, 0);
    let flt = filter::SELF;
    let asm = format!("EXILE r0\nLINK r0, #44\nDELAY #44, #{flt}, #{key}\nRET");
    let mut ops = [Op::ZERO; 16];
    let n = assemble(&asm, &mut ops).expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 32];
    let mut payload = [0u16; 32];
    let mut ctx = Context::seats(0, 0);
    ctx.slots[Ctx::Source as usize] = src.to_u32();
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *w.x),
        },
    );
    ex.regs.r[0] = victim.to_u32();
    ex.run::<Undo, (), St, Never>(&mut w.g, &mut w.d, &mut (), &mut Never, &routine, 100)
        .unwrap();
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*w.g == before, "rollback is byte-equal");
}
