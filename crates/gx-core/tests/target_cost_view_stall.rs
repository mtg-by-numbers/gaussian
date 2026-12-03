//! The target and cost stages count their view stalls (#1376 items 23, 24):
//! a `chars` view-pool capacity error during a target list or the cost stage
//! is a counted `Capacity::View` stall (D5, D6;
//! `docs/hld/04-control-stack.md` "Failure modes"), never a decision with no
//! option and never an abandoned activation with `env.stalls == 0`.
//!
//! The harness is `common::view_stall`: a battlefield permanent whose
//! layer-4 `AddSubtypes` static overflows `ChEntry`'s subtype cells, so any
//! stale `pull(ViewId::Chars)` fails. Every `step` under test runs armed with
//! zero allocations.

gx_alloc::install!();

mod common;

use core::mem::offset_of;

use common::view_stall::{
    Never, OVERFLOW_CARD, OverflowProgram, PLAIN_CARD, Quiet, SAC_ABILITY_CARD, SAC_ROUTINE,
    TARGET_ABILITY_CARD, TARGET_ABILITY_ROUTINE, TARGET_SPELL_CARD, assert_chars_overflow,
    assert_view_stall, base_world, create_on_bf, free_slot,
};
use gx_core::control::{Ctx, Env, FrameKind, activate, cast, step};
use gx_state::journal::Full;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::ViewId;

const H: usize = FrameHeader::SIZE;

/// The body below the header of a `Cast`-shaped frame (`CastFrame`'s layout,
/// shared by the `Activate` frame).
fn body() -> [u8; CastFrame::SIZE - H] {
    [0u8; CastFrame::SIZE - H]
}

/// `offset_of!` is frame-absolute; `body` starts at the header's end.
fn put_u16(b: &mut [u8; CastFrame::SIZE - H], off: usize, v: u16) {
    let at = off - H;
    b[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn put_u32(b: &mut [u8; CastFrame::SIZE - H], off: usize, v: u32) {
    let at = off - H;
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_u8(b: &mut [u8; CastFrame::SIZE - H], off: usize, v: u8) {
    b[off - H] = v;
}

/// (a) A `Cast` frame paused at `stage::TARGETS` with one target: `step` must
/// count the `chars` stall, not pose a 0-option target decision.
#[test]
fn cast_target_list_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let spell = create_on_bf(&mut g, &mut d, TARGET_SPELL_CARD, 0, false);
    let _plain = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
    // Warm `chars` so a dropped pull would list the plain creature.
    gx_view::derive::pull(&*g, &mut *d, &OverflowProgram, &mut *x, ViewId::Chars)
        .expect("initial chars pull succeeds");
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
    {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let mut b = body();
        put_u32(&mut b, offset_of!(CastFrame, obj), spell.to_u32());
        put_u8(&mut b, offset_of!(CastFrame, cursor), 0);
        put_u8(&mut b, offset_of!(CastFrame, n_tgt), 1);
        put_u8(&mut b, offset_of!(CastFrame, seat), 0);
        cx.push(FrameKind::Cast, cast::stage::TARGETS, &b)
            .expect("push Cast");
    }

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "cast_targets");
}

/// (b) An `Activate` frame paused at `stage::TARGETS` with a pending target:
/// `step` must count the `chars` stall, not pose a 0-option target decision.
#[test]
fn activate_target_list_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let src = create_on_bf(&mut g, &mut d, TARGET_ABILITY_CARD, 0, false);
    let _plain = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
    gx_view::derive::pull(&*g, &mut *d, &OverflowProgram, &mut *x, ViewId::Chars)
        .expect("initial chars pull succeeds");
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);
    // The ability's stack object names no permanent: nothing to skip.
    let stack_obj = ObjRef {
        slot: free_slot(&g),
        incarnation: 1,
    };

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
    {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let mut b = body();
        put_u32(&mut b, offset_of!(CastFrame, obj), src.to_u32());
        put_u16(
            &mut b,
            offset_of!(CastFrame, ability),
            TARGET_ABILITY_ROUTINE,
        );
        put_u32(&mut b, offset_of!(CastFrame, modes), stack_obj.to_u32());
        put_u8(&mut b, offset_of!(CastFrame, cursor), 0);
        put_u8(&mut b, offset_of!(CastFrame, n_tgt), 1);
        put_u8(&mut b, offset_of!(CastFrame, seat), 0);
        cx.push(FrameKind::Activate, activate::stage::TARGETS, &b)
            .expect("push Activate");
    }

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "activate_targets");
}

/// (c) An `Activate` frame paused at `stage::COSTS` with a sacrifice leg:
/// `step` must count the `chars` stall before any leg runs, and the frame must
/// stay on the control stack (never abandoned with `env.stalls == 0`).
#[test]
fn activate_cost_leg_view_stall_keeps_the_frame() {
    let (mut g, mut d, mut x) = base_world();
    let src = create_on_bf(&mut g, &mut d, SAC_ABILITY_CARD, 0, false);
    let _plain = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
    gx_view::derive::pull(&*g, &mut *d, &OverflowProgram, &mut *x, ViewId::Chars)
        .expect("initial chars pull succeeds");
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
    {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let mut b = body();
        put_u32(&mut b, offset_of!(CastFrame, obj), src.to_u32());
        put_u16(&mut b, offset_of!(CastFrame, ability), SAC_ROUTINE);
        put_u8(&mut b, offset_of!(CastFrame, seat), 0);
        // A mana ability that skips the stack: an abandoned activation pops.
        put_u8(
            &mut b,
            offset_of!(CastFrame, flags),
            activate::flag::NO_STACK,
        );
        put_u8(&mut b, offset_of!(CastFrame, part), 0);
        cx.push(FrameKind::Activate, activate::stage::COSTS, &b)
            .expect("push Activate");
    }
    let (top, depth) = (g.control.top, g.control.depth);

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "activate_costs");
    assert_eq!(
        (g.control.top, g.control.depth),
        (top, depth),
        "the cost stage must keep its frame: a stall is not an abandoned activation"
    );
}
