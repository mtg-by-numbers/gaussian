//! `COPY_VALUE` (CR 707.2, 608.2h, 707.2b): registers `a` and `a + 1` get an
//! object's copiable values as the effect begins — from `chars` while it is
//! live and from its held last-known information once it has left — and `a` is
//! dead when neither has the object, so the effect adds nothing (CR 608.2b).
//! Every engine call runs with the allocation guard armed.

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Regs, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, Purpose, SourceFlag, stack_word};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::{ObjRef, n4};
use gx_view::ce::part::copy_val;
use gx_view::derive::{Buffer, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

/// The card a live slot holds.
const CARD: u16 = 7;
/// The card a departed slot held.
const GONE: u16 = 9;
/// The register pair a copy part reads (`gx_compile::layout::copy::COPY_REGS`).
const COPY: usize = 6;

struct Book;

impl gx_view::ce::part::Program for Book {
    fn face(&self, _: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face::default()
    }
}

struct Log;

impl FullLog for Log {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct NoChance;

impl ChanceSource for NoChance {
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
    group: Option<u16>,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        for s in 0..4 {
            g.seats[s].life = 40;
        }
        g.header.slot_high = 2;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            group: None,
        }
    }

    /// Puts `card` in slot `si`, on the battlefield, as a live object.
    fn live(&mut self, si: usize, card: u16) -> u32 {
        let bf = gx_state::zone::battlefield(4);
        self.g.slots[si].card = card;
        self.g.slots[si].face = 0;
        self.g.slots[si].zone = bf;
        self.g.slots[si].incarnation = 1;
        if let Some(w) = self.g.free.get_mut(si / 32) {
            *w &= !(1 << (si % 32));
        }
        ObjRef {
            slot: si as u16,
            incarnation: 1,
        }
        .to_u32()
    }

    /// Sends slot `si` to its owner's graveyard, holding its `chars` entry as
    /// last-known information row `row` (CR 608.2h).
    fn leave(&mut self, si: usize, row: usize) {
        gx_view::chars::pull(&*self.g, &mut *self.d, &Book, &mut *self.x).expect("chars");
        let at = ChEntry::SIZE * si;
        let mut copy = [0u8; ChEntry::SIZE];
        copy.copy_from_slice(&self.d.view().chars[at..at + ChEntry::SIZE]);
        let old = ObjRef {
            slot: si as u16,
            incarnation: 1,
        }
        .to_u32();
        let to = gx_state::zone::graveyard(0);
        self.g.slots[si].zone = to;
        self.g.slots[si].incarnation = 2;
        self.g.lki[row] = Lki {
            old,
            chars_copy: copy,
            refs: 1,
            ..Lki::ZERO
        };
        if let Some(w) = self.g.lki_free.get_mut(row / 32) {
            *w &= !(1 << (row % 32));
        }
        // An LKI row in an event group's targets run: incarnation 0 marks a row.
        self.g.targets[0] = ObjRef {
            slot: row as u16,
            incarnation: 0,
        };
        self.group = Some(stack_word::at(0, 1));
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<Regs, ExecError> {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let ctx = Context::seats(0, 0);
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Book, &mut *self.x),
            },
        );
        ex.group = self.group;
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, NoChance>(
            &mut self.g,
            &mut self.d,
            &mut Log,
            &mut NoChance,
            &routine,
            1000,
        );
        let out = ex.regs;
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|_| out)
    }
}

/// The two registers a `CopyVal` is held in.
fn packed(regs: Regs) -> [u32; 2] {
    [regs.r[COPY], regs.r[COPY + 1]]
}

/// The registers `CopyVal` `v` occupies, as `u32`s.
fn want(v: u32) -> [u32; 2] {
    let [lo, hi, _] = copy_val::to_regs(v);
    [u32::from(lo as u16), u32::from(hi as u16)]
}

const COPY_VALUE: &str = "COPY_VALUE r6, r0, #0\nRET";

/// CR 707.2: a live object's copiable values, as `chars` holds them.
#[test]
fn a_live_object_copies_its_current_values() {
    let mut w = World::new();
    let obj = w.live(0, CARD);
    let r = w.run(COPY_VALUE, &[obj]).expect("COPY_VALUE runs");
    assert_eq!(packed(r), want(copy_val::pack(CARD, 0, 0)));
    assert_eq!(r.dead & (1 << COPY), 0, "the destination stays live");
}

/// CR 608.2h, 707.2: an object that has left is read from its held
/// last-known information.
#[test]
fn a_departed_object_copies_its_held_values() {
    let mut w = World::new();
    let obj = w.live(0, GONE);
    w.leave(0, 0);
    let r = w.run(COPY_VALUE, &[obj]).expect("COPY_VALUE runs");
    assert_eq!(packed(r), want(copy_val::pack(GONE, 0, 0)));
    assert_eq!(r.dead & (1 << COPY), 0);
}

/// CR 608.2b: with neither the object nor its last-known information, the
/// destination register is dead and the effect adds nothing.
#[test]
fn a_gone_object_with_no_last_known_information_kills_the_register() {
    let mut w = World::new();
    let obj = w.live(0, GONE);
    w.g.slots[0].incarnation = 2;
    let r = w.run(COPY_VALUE, &[obj]).expect("COPY_VALUE runs");
    assert_ne!(r.dead & (1 << COPY), 0, "the destination is dead");
}

/// CR 608.2b: a dead source operand kills the destination too.
#[test]
fn a_dead_source_operand_kills_the_register() {
    let mut w = World::new();
    let r = w.run(COPY_VALUE, &[0; 8]).expect("COPY_VALUE runs");
    assert_ne!(r.dead & (1 << COPY), 0);
}
