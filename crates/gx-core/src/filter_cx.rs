//! `gx-core::filter_cx`: the filter context a scan prepares once.
//!
//! Design: the filters design, section 3 ("Cost").
//!
//! A target scan, a cast candidate scan and a castability check test many
//! objects against one filter. What the filter reads that is not the object
//! (the ability's attached host, its source card, its source's choice, X) is
//! the same for every candidate, so [`prepare`] reads it once per scan and the
//! per-candidate test only reads the candidate. Every lookup here is a pure
//! read of the store; nothing emits.
//!
//! Later lanes fill their own operand kinds in [`read`] (computed operands),
//! [`targets`] (earlier targets) and [`regs`] (routine registers).

use gx_prog::filter::{Filter, FilterCx, needs};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer;

use crate::control::{Ctx, GameStore, StepError};

mod read;
pub(crate) mod regs;
pub(crate) mod targets;

/// The filter context for testing `f` for a spell or ability controlled by
/// seat `by`, whose source is `source` (an `ObjRef`, 0 for none) and whose
/// stack object is `q` (CR 608.2b): exactly what a per-candidate build would
/// fill. A filter that matches anything reads nothing, so it gets the empty
/// context.
#[inline]
pub(crate) fn prepare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    by: u8,
    source: u32,
    q: u32,
) -> Result<FilterCx, StepError> {
    if f.is_any() {
        return Ok(FilterCx::default());
    }
    let mut fx = FilterCx {
        controller: by,
        seats: cx.seats() as u8,
        source,
        attached: if f.reads_attached() {
            crate::trigger::attached_of(cx.g.regions().slots, source)
        } else {
            0
        },
        source_card: if f.reads_source_card() {
            crate::act::lki::source_card_for_target(cx.g, source, q)
        } else {
            0
        },
        protector: crate::chosen::protector_cx(cx.g, f, source),
        // CR 506.2, 508.5: the source attacker's defending player (live combat
        // row first, else the attack trigger's saved seat), read only for the
        // defending-player atom.
        defending: if f.reads_defending() {
            crate::control::combat::defended::defending_of_stack(
                cx.g,
                &cx.d.view(),
                cx.env.derive.prog,
                source,
                q,
            )
        } else {
            gx_prog::filter::NO_DEFENDING
        },
        // CR 510.2: the source's damage seats, read only for the history atom.
        mark: crate::target::mark_of(cx.g, f, source),
        // CR 603.2: the triggering event's player, read only for the
        // event-player atom.
        event_player: if f.reads_event_player() {
            crate::trigger::player::event_seat(cx.g, q)
        } else {
            gx_prog::filter::NO_EVENT_PLAYER
        },
        ..FilterCx::default()
    };
    // CR 607.2: the ability's source's own choice, read only for an atom that
    // asks for it.
    if f.reads_chosen() {
        crate::chosen::fill_cx(cx.g, &mut fx);
    }
    // CR 107.3a, 601.2b: X is announced before targets are chosen, and kept
    // on the stack object `q` through resolution (608.2b).
    if f.reads_x() {
        let n = cx.layout_seats();
        fx.x = crate::target::stack_x(cx.g.regions().slots, n, q);
    }
    if f.needs & needs::OPERANDS != 0 {
        read::fill(cx, f, &mut fx, q)?;
    }
    if f.needs & needs::TARGETS != 0 {
        targets::fill(cx, f, &mut fx, q)?;
    }
    Ok(fx)
}
