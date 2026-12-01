//! `gx-core::control::combat::require`: attack requirements (CR 508.1d), the
//! reader the declare-attackers frame asks.
//!
//! A requirement is a bit of the object's `chars` entry, set by the layer
//! walk's last sweep like the restrictions (`ch_flag::MUST_ATTACK`: "attacks
//! each combat if able").
//!
//! The declaration is one `ATTACK` at a time in slot order, so the maximum
//! rule (508.1d, "obey as many requirements as possible") reads: while a
//! candidate with a requirement stands at or after the cursor, no later slot
//! is offered and `DONE` is not (the requirement would be dropped while it
//! can be obeyed).
//!
//! Attack costs (508.1g to 508.1j) are not built, so no requirement is ever
//! made unaffordable (508.1d); with no costs, restrictions the same frame
//! already holds (`rule::may_attack`) are the only thing that makes a
//! creature unable.
//!
//! Cost: a flag read per candidate when the program has a rule.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::Unit;
use crate::control::{Ctx, GameStore};

/// Whether creature `u` attacks each combat if able (CR 508.1d).
#[inline]
pub(super) fn must_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    if !cx.env.derive.prog.has_rules() {
        return false;
    }
    let v = cx.d.view();
    chars::get(&v, usize::from(u.obj.slot)).is_some_and(|e| e.flags & ch_flag::MUST_ATTACK != 0)
}
