//! View-pool capacity stalls in `control` surface as counted `Capacity::View`
//! stalls (issue #481 item 1; `docs/hld/04-control-stack.md`).
//!
//! Each test constructs a minimal two-seat `n4::Store` with a battlefield
//! permanent whose layer-4 `AddSubtypes` static overflows `ChEntry`'s subtype
//! cells, so any stale `pull(ViewId::Chars)` fails with
//! `DeriveError::Capacity(ViewId::Chars)`. Every `step` under test runs armed
//! with zero allocations and must return `Err(StepError::Stall(_))` with
//! `env.stalls == 1`.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::CREATURE;
use gx_core::control::{
    Ctx, Env, FrameKind, StepError, activate, combat, is_stall, priority, step,
};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::{Event, Purpose, SourceFlag, emit};
use gx_state::journal::{Capacity, CapacityExceeded, Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, layer};
use gx_view::derive::{DeriveError, ViewId};

const OVERFLOW_CARD: u16 = 1;
const PLAIN_CARD: u16 = 2;
const SICK_TAP_CARD: u16 = 3;

const TAP_ROUTINE: u16 = 41;
const RET_OPS: [Op; 1] = [Op::ZERO];

const OVERFLOW_STATICS: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: 0,
}];

fn tap_ability() -> Ability<'static> {
    Ability {
        cost: [0; 8],
        tap: true,
        mana: true,
        effect: Spell {
            timing: Timing::Instant,
            ops: &RET_OPS,
            routine: TAP_ROUTINE,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

/// Program whose `OVERFLOW_CARD` fills all subtype cells on its base face and
/// carries a layer-4 `AddSubtypes` static adding one more subtype, provoking
/// `DeriveError::Capacity(ViewId::Chars)` on any stale `chars` pull.
struct OverflowProgram;

impl Program for OverflowProgram {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        if card == OVERFLOW_CARD {
            core::array::from_fn(|i| (i + 1) as u16)
        } else {
            [0; SUBTYPE_CELLS]
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == OVERFLOW_CARD {
            &OVERFLOW_STATICS
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if routine == 1 && part == 0 {
            Some(Part {
                layer: layer::L4,
                op: CeOp::AddSubtypes,
                arg: (SUBTYPE_CELLS as u64) + 1,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: CeFilter::SELF,
            })
        } else {
            None
        }
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        (card == SICK_TAP_CARD && face == 0 && i == 0).then(tap_ability)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == TAP_ROUTINE).then(tap_ability)
    }
}

struct Quiet;

impl FullLog for Quiet {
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

fn create_on_bf(g: &mut n4::Store, d: &mut n4::Derived, card: u16, seat: u8, sick: bool) -> ObjRef {
    let slot = (0..g.slots.len())
        .find(|&i| zone::bit(&g.free, i))
        .expect("a free slot") as u32;
    let to = pack_dest(zone::battlefield(4), Pos::Top);
    let ev = Event::zone_move(1, slot, to, Cause::Create)
        .with_b(u32::from(card) | (u32::from(seat) << 24));
    let mut log = Quiet;
    let o = emit::<Full, _, _>(g, d, &mut log, &ev, &[]).expect("create emits");
    let s = &mut g.slots[o.slot as usize];
    s.set_controller(seat);
    if sick {
        s.status |= status::SICK;
    } else {
        s.status &= !status::SICK;
    }
    o
}

fn base_world() -> (Box<n4::Store>, Box<n4::Derived>, Box<Scratch>) {
    let mut g = Box::new(n4::Store::EMPTY);
    let d = Box::new(n4::Derived::ZERO);
    let x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = 2;
    g.turn_plan.active = 0;
    (g, d, x)
}

fn assert_chars_overflow(g: &n4::Store, d: &mut n4::Derived, x: &mut Scratch) {
    assert_eq!(
        gx_view::derive::pull(g, d, &OverflowProgram, x, ViewId::Chars),
        Err(DeriveError::Capacity(ViewId::Chars)),
    );
}

fn assert_view_stall(res: Result<gx_core::control::Outcome, StepError>, stalls: u32, label: &str) {
    let err = match res {
        Err(e) => e,
        Ok(out) => panic!("{label}: expected StepError::Stall, got Ok({out:?}) (stalls={stalls})"),
    };
    assert!(
        is_stall(&err),
        "{label}: expected counted stall, got {err:?}"
    );
    assert!(
        matches!(
            err,
            StepError::Stall(CapacityExceeded {
                what: Capacity::View,
                ..
            })
        ),
        "{label}: expected Capacity::View stall, got {err:?}"
    );
    assert_eq!(stalls, 1, "{label}: env.stalls must count the view stall");
}

/// (a) At a declare-attackers decision, a `chars` view-pool capacity error is
/// a counted stall rather than reading stale `chars` and returning `Ok`.
#[test]
fn declare_attackers_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let _attacker = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
    // Warm `chars` so a dropped pull would leave the plain attacker visible.
    gx_view::derive::pull(&*g, &mut *d, &OverflowProgram, &mut *x, ViewId::Chars)
        .expect("initial chars pull succeeds");
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
    {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        combat::attack::push(&mut cx, 0).expect("push DeclareAttackers");
    }

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "declare_attackers");
}

/// (b) At a priority decision with a summoning-sick creature that has a `{T}`
/// ability, a `chars` view-pool capacity error is a counted stall rather than
/// returning `Ok` with `env.stalls == 0`.
#[test]
fn priority_sick_tap_ability_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let _sick = create_on_bf(&mut g, &mut d, SICK_TAP_CARD, 0, true);
    gx_view::derive::pull(&*g, &mut *d, &OverflowProgram, &mut *x, ViewId::SbaCand)
        .expect("initial sba_cand pull succeeds");
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
    {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let at = priority::push(&mut cx, 0).expect("push Priority");
        // Mark CR 117.5's SBA/trigger loop done so `step` poses the Priority
        // decision and runs priority enumeration directly.
        cx.set(
            at as usize + offset_of!(FramePriority, flags),
            1,
            u64::from(priority::flag::LOOP_DONE),
        )
        .expect("set LOOP_DONE");
    }

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "priority_sick_tap");
}

/// Direct guard for `activate::pay` -> `can_tap`: paying `{T}` on a
/// summoning-sick creature when `chars` overflows must stall instead of
/// dropping the pull and tapping through stale `chars`.
#[test]
fn activate_pay_can_tap_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let sick = create_on_bf(&mut g, &mut d, SICK_TAP_CARD, 0, true);
    // Warm `chars` so a dropped pull in `can_tap` reads the stale creature
    // entry (sick, no haste), returns `false`, and abandons instead of stalling.
    gx_view::derive::pull(&*g, &mut *d, &OverflowProgram, &mut *x, ViewId::Chars)
        .expect("initial chars pull succeeds");
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
    {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let at = priority::push(&mut cx, 0).expect("push Priority");
        cx.set(
            at as usize + offset_of!(FramePriority, flags),
            1,
            u64::from(priority::flag::LOOP_DONE),
        )
        .expect("set LOOP_DONE");

        // Push an Activate frame at stage::PAY for the summoning-sick `{T}`
        // mana ability so `step` enters `activate::pay` -> `can_tap`.
        const H: usize = FrameHeader::SIZE;
        let mut body = [0u8; CastFrame::SIZE - H];
        body[offset_of!(CastFrame, obj) - H..offset_of!(CastFrame, obj) - H + 4]
            .copy_from_slice(&sick.to_u32().to_le_bytes());
        body[offset_of!(CastFrame, ability) - H..offset_of!(CastFrame, ability) - H + 2]
            .copy_from_slice(&TAP_ROUTINE.to_le_bytes());
        body[offset_of!(CastFrame, seat) - H] = 0;
        body[offset_of!(CastFrame, flags) - H] = activate::flag::NO_STACK;
        cx.push(FrameKind::Activate, activate::stage::PAY, &body)
            .expect("push Activate");
    }

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "activate_pay_can_tap");
}
