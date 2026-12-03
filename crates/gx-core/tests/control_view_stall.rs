//! View-pool capacity stalls in `control` surface as counted `Capacity::View`
//! stalls (issue #481 item 1; `docs/hld/04-control-stack.md`).
//!
//! The harness is `common::view_stall`; each test builds the store it needs,
//! asserts the stale `chars` pull overflows, and runs one `step` armed with
//! zero allocations that must return `Err(StepError::Stall(_))` with
//! `env.stalls == 1`.

gx_alloc::install!();

mod common;

use core::mem::offset_of;

use common::view_stall::{
    Never, OVERFLOW_CARD, OverflowProgram, PLAIN_CARD, Quiet, SICK_TAP_CARD, TAP_ROUTINE,
    assert_chars_overflow, assert_view_stall, base_world, create_on_bf,
};
use gx_core::control::{Ctx, Env, FrameKind, activate, combat, priority, step};
use gx_state::journal::Full;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::derive::ViewId;

/// The body below the header of an `Activate` frame paying `routine` on the
/// permanent `obj`, with its `{T}`-only no-stack flags.
fn activate_body(obj: u32, routine: u16, seat: u8) -> [u8; CastFrame::SIZE - FrameHeader::SIZE] {
    const H: usize = FrameHeader::SIZE;
    let mut body = [0u8; CastFrame::SIZE - H];
    let obj_at = offset_of!(CastFrame, obj) - H;
    body[obj_at..obj_at + 4].copy_from_slice(&obj.to_le_bytes());
    let routine_at = offset_of!(CastFrame, ability) - H;
    body[routine_at..routine_at + 2].copy_from_slice(&routine.to_le_bytes());
    body[offset_of!(CastFrame, seat) - H] = seat;
    body[offset_of!(CastFrame, flags) - H] = activate::flag::NO_STACK;
    body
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
        let body = activate_body(sick.to_u32(), TAP_ROUTINE, 0);
        cx.push(FrameKind::Activate, activate::stage::PAY, &body)
            .expect("push Activate");
    }

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "activate_pay_can_tap");
}
