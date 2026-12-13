//! `gx-core::control::activate::costs::grant`: the "activate only once" mark of an
//! ability an effect granted belongs to the grant, not to the routine (CR 602.5c).
//!
//! Two effects that give one permanent the same ability give it two abilities, each
//! with its own restriction. The `chars` chain lists a grant by its routine alone, so
//! the grant is found as the walk applies it: [`gx_view::chars::layer6_trace`] reports
//! each layer-6 entry with its timestamp (CR 613.7), and the ability's place among the
//! granted ones names the entry. The mark's value is then a fold of that timestamp and
//! the routine, with bit 15 set (a printed ability's value is its routine id, below
//! it). The key is made when the ability is offered and when it begins; the `Activate`
//! frame keeps it in its `from` and `face` bytes, which only a spell uses.
//!
//! Cost: nothing for an ability with no "only once" leg or a printed one; a granted one
//! pays one layer-6 walk per readiness test. Design:
//! [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::act_sets;
use gx_view::ce::part::Op;
use gx_view::chars;
use gx_view::derive::ViewId;

use super::super::super::{Ctx, GameStore};
use super::super::plain;

/// Where the frame keeps the key (two bytes: `from` and `face`, a spell's alone).
pub(in crate::control::activate) const KEY: usize = offset_of!(CastFrame, from);

/// The granted abilities one walk of a permanent lists that a key can name.
const LISTED: usize = 16;

/// The mark value of the ability at place `at` (its index plus one, 0 for none known)
/// of the permanent in `slot`, whose routine is `routine`: 0 when it is a printed
/// ability or the grant cannot be found, and the mark is then the routine's.
pub(super) fn key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    routine: u16,
    at: u8,
) -> u16 {
    // Engine point `once-ever-grant-key-ignored` (CR 602.5c): wrong, a granted
    // ability is marked by its routine, as a printed one is.
    if gx_state::mutant::on("once-ever-grant-key-ignored") {
        return 0;
    }
    let Some(i) = at.checked_sub(1) else {
        return 0;
    };
    let prog = cx.env.derive.prog;
    if cx.pull(ViewId::Chars).is_err() {
        return 0;
    }
    let face = plain::face_of(cx.g, &*cx.d, prog, slot);
    let own = face.map_or(0, |(card, f)| act_sets::own_count(prog, card, f));
    let Some(j) = i.checked_sub(own) else {
        return 0;
    };
    let mut list = [(0u16, 0u32); LISTED];
    let (mut n, mut over) = (0usize, false);
    let env = &mut *cx.env;
    let walked = chars::layer6_trace(
        &*cx.g,
        &mut *cx.d,
        &env.derive.prog,
        &mut env.derive.work,
        usize::from(slot),
        &mut |s| {
            if !s.reaches {
                return;
            }
            match s.op {
                // CR 113.10b: a removal drops every grant before it.
                Op::RemoveAll => n = 0,
                Op::GrantActivated | Op::GrantTrigger => {
                    let r = s.arg as u16;
                    if prog.ability_by_routine(r).is_none() {
                        return;
                    }
                    match list.get_mut(n) {
                        Some(d) => {
                            *d = (r, s.ts);
                            n += 1;
                        }
                        None => over = true,
                    }
                }
                _ => {}
            }
        },
    );
    match list.get(usize::from(j)) {
        Some(&(r, ts)) if walked.is_ok() && !over && usize::from(j) < n && r == routine => {
            fold(routine, ts)
        }
        _ => 0,
    }
}

/// The mark value of the grant of `routine` made at timestamp `ts`.
const fn fold(routine: u16, ts: u32) -> u16 {
    let t = (ts ^ ts >> 16) as u16;
    0x8000 | t.wrapping_mul(0x2545) ^ routine
}
