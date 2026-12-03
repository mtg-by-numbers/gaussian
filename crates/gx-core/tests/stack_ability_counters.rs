//! CR 122.1: a counter is put on a permanent, a player or a card, never on an
//! ability. A triggered ability keeps its event's amount in `counters_1`
//! (`08-triggers.md` "Event words"), so `COUNT_COUNTERS` of any kind on a
//! stack ability is 0 even when the amount's low byte names a counter kind
//! (#1375 item 17).

gx_alloc::install!();

use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pending_to_bytes, trig_put,
};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit};
use gx_state::journal::{FullLog, FullMark, NoJournal};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

/// The journal a run's rows are thrown away in.
struct Count;

impl FullLog for Count {
    fn append(&mut self, _ev: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// No op of these routines asks for chance: any draw is an error.
struct NoChance;

impl ChanceSource for NoChance {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _purpose: Purpose, _bound: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _order: &mut [u16]) -> Result<(), ChanceError> {
        Ok(())
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).expect("emits")
}

fn store() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    (g, Box::new(Dv::ZERO))
}

/// A four-seat store holding one triggered ability on the stack, slot 20,
/// whose pending record carries `amount` in its event words.
fn triggered_ability(amount: u16) -> (Box<St>, Box<Dv>, ObjRef) {
    let (mut g, mut d) = store();
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        amount,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let pend = Event::new(K::TriggerPend, 1).with_a(0).with_cause(0);
    em(&mut g, &mut d, pend, &w);
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(20)
        .with_b(5)
        .with_c(1);
    let ab = em(&mut g, &mut d, push, &[]);
    let put = Event::new(K::TriggerPut, 1)
        .with_a(ab.to_u32())
        .with_c(0)
        .with_cause(trig_put::PUT);
    em(&mut g, &mut d, put, &[]);
    (g, d, ab)
}

/// A card in seat 0's hand, cast onto the stack as a spell (slot 0).
fn spell() -> (Box<St>, Box<Dv>, ObjRef) {
    let (mut g, mut d) = store();
    let create =
        Event::zone_move(0, 0, pack_dest(zone::hand(0), Pos::Bottom), Cause::Create).with_b(7);
    let card = em(&mut g, &mut d, create, &[]);
    let push = Event::new(K::PushSpell, 1)
        .with_a(card.to_u32())
        .with_b(0)
        .with_seat(0);
    let sp = em(&mut g, &mut d, push, &[]);
    (g, d, sp)
}

/// Runs `text` with `regs` preloaded, armed against allocation; returns the
/// registers.
fn run(g: &mut St, d: &mut Dv, text: &str, regs: &[u32]) -> [u32; 8] {
    let mut ops = [Op::ZERO; 8];
    let n = assemble(text, &mut ops).expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 64];
    let mut payload = [0u16; 128];
    let mut scratch = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *scratch),
        },
    );
    ex.regs.r[..regs.len()].copy_from_slice(regs);
    ex.run::<NoJournal, Count, St, NoChance>(g, d, &mut Count, &mut NoChance, &routine, 1000)
        .expect("runs");
    let out = ex.regs.r;
    assert_eq!(armed.disarm(), 0, "exec allocated");
    out
}

#[test]
fn stack_ability_event_amount_is_not_a_counter() {
    let (mut g, mut d, ab) = triggered_ability(300);
    let si = usize::from(ab.slot);
    assert_eq!(g.slots[si].stack_source, 5, "a triggered stack ability");
    assert_eq!(g.slots[si].counters_1, 300, "the amount rides here");
    // 300 & 0xff = 44: the low byte decodes as a counter kind id.
    let r = run(
        &mut g,
        &mut d,
        "COUNT_COUNTERS r1, r0, #44\nRET",
        &[ab.to_u32()],
    );
    assert_eq!(r[1], 0, "an ability has no counters (CR 122.1)");
}

/// The same cells on a spell (`stack_source` 0) are counters: the gate is
/// the ability mark, not the stack.
#[test]
fn spell_counters_still_count() {
    let (mut g, mut d, sp) = spell();
    assert_eq!(g.slots[usize::from(sp.slot)].stack_source, 0, "a spell");
    let r = run(
        &mut g,
        &mut d,
        "ADD_COUNTERS r0, #44, #2\nCOUNT_COUNTERS r1, r0, #44\nRET",
        &[sp.to_u32()],
    );
    assert_eq!(r[1], 2, "two counters on a spell");
}
