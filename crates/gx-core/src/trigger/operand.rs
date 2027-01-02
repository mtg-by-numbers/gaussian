//! A trigger subject filter's computed operands (CR 603.2, 603.4): a compare
//! against a characteristic of the ability's source ("a creature with greater
//! power than this creature enters"), read as the event is seen. The compiler
//! stores only [`kind::PROP_OF`], [`kind::COUNTERS_OF`] and [`kind::CHOSEN`] at this site
//! (`gx-compile::filter::fills::TRIGGER`).
//! A source that is no longer an object, and the power or toughness of a
//! noncreature source (CR 208.3), are no value: the atom fails ([`X_DEAD`]),
//! so "greater than this creature's power" never holds against a noncreature
//! (CR 702.100c).

use gx_prog::filter::operand::kind;
use gx_prog::filter::{Filter, FilterCx, X_DEAD, needs};
use gx_state::event::EmitStore;
use gx_view::chars::{self, count};

/// Fills the source reads `f` compares against into `cx` (operand slot 0 into
/// [`FilterCx::x`], slot 1 into [`FilterCx::x1`]); a filter with no computed
/// operand pays one bit test.
#[inline]
pub(super) fn fill<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    f: &Filter,
    cx: &mut FilterCx,
) {
    // Engine point (CR 603.2): the trigger path leaves the operands unread.
    if f.needs & needs::OPERANDS != 0 && !gx_state::mutant::on("trigger-operand-unread") {
        fill_slow(g, v, f, cx);
    }
}

#[cold]
#[inline(never)]
fn fill_slow<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    f: &Filter,
    cx: &mut FilterCx,
) {
    let slot = super::slot_of(g, cx.source);
    let source = slot.and_then(|si| chars::get(v, si));
    for (i, o) in f.ops.iter().take(usize::from(f.ops_n)).enumerate() {
        if o.kind == kind::COUNTERS_OF {
            // CR 122.1, 603.2: counters of kind `arg` on the trigger's source or its controller.
            let n = if o.reg == kind::YOU {
                crate::filter_cx::read::seat_counters(g, cx.controller, o.arg as u8)
            } else {
                crate::filter_cx::read::live_counters(g, slot, o.arg as u8)
            };
            *(if i == 0 { &mut cx.x } else { &mut cx.x1 }) = n;
            continue;
        }
        if o.kind == kind::CHOSEN {
            // CR 607.2d: the number the source chose as it entered; none chosen, none equal.
            let n = slot.and_then(|si| crate::chosen::chosen_number(g, si));
            *(if i == 0 { &mut cx.x } else { &mut cx.x1 }) = n.map_or(X_DEAD, |n| n as i16);
            continue;
        }
        if o.kind != kind::PROP_OF {
            continue;
        }
        // CR 208.3, 608.2b: a gone source, or a noncreature's power or
        // toughness, is no value, and its atom fails.
        let n = source
            .as_ref()
            .and_then(|e| count::prop_if_any(e, o.prop))
            .map_or(X_DEAD, |n| {
                n.clamp(i32::from(X_DEAD) + 1, i32::from(i16::MAX)) as i16
            });
        if i == 0 {
            cx.x = n;
        } else {
            cx.x1 = n;
        }
    }
}
