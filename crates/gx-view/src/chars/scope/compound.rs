//! `gx-view::chars::scope::compound`: a static ability's condition as the walk asks it (CR
//! 611.3a, 613.6), and the `COMPOUND` condition, a tree of the others (CR 608.2c, 109.5).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Static conditions").

use super::board::Board;
use crate::ce::part::static_cond;
use core::cell::Cell;
use gx_prog::cond_tree::Group;
use gx_prog::filter::Filter;
use gx_prog::static_cond::Compound;
use gx_state::store::d06_layers::CeEntry;

/// One condition code with its argument and filter, asked for the static of entry `e`.
pub(in crate::chars) struct Ask<'a> {
    pub e: &'a CeEntry,
    pub code: u8,
    /// `(mask, n)`, without the flag of a negation.
    pub arg: (u16, u8),
    pub filter: Option<&'a Filter>,
}

/// Whether the condition tree of entry `e` holds for the effect's controller `ctl`. "Some
/// player" asks what stands under it of each player of the group still in the game (CR
/// 800.4a). A row without its tree holds nothing.
#[cold]
#[inline(never)]
pub(super) fn compound_holds<B: Board>(b: &B, e: &CeEntry, ctl: u8) -> bool {
    let Some(slot) = b.facts().slots.get(e.src as u16 as usize) else {
        return false;
    };
    let (card, face, idx) = crate::ce::cond::entry_static(b.facts(), b.prog(), slot, e);
    let tree = b.prog().static_cond_tree(card, face, idx);
    let Some(c) = tree else {
        return false;
    };
    tree_holds(b, e, ctl, &c, false).unwrap_or(true)
}

/// Whether `c`, a tree of entry `e`'s own static, holds as the permanent enters: every leaf
/// must itself be askable as it enters (CR 614.12), and an unaskable one gives `None`.
#[cold]
#[inline(never)]
pub(super) fn compound_entering<B: Board>(
    b: &B,
    e: &CeEntry,
    ctl: u8,
    c: &Compound<'_>,
) -> Option<bool> {
    if c.leaves.iter().any(|l| !static_cond::gate(l.code).enters) {
        return None;
    }
    tree_holds(b, e, ctl, c, true)
}

/// The tree `c` asked of `b` with `ctl` as its "you" (CR 608.2c, 109.5). Strict propagates an
/// unasked leaf as `None`; otherwise a leaf the board cannot answer holds, as the walk's
/// default.
fn tree_holds<B: Board>(
    b: &B,
    e: &CeEntry,
    ctl: u8,
    c: &Compound<'_>,
    strict: bool,
) -> Option<bool> {
    let absent = Cell::new(false);
    let mut leaf = |k: u8, seat: u8| {
        let Some(l) = c.leaves.get(usize::from(k)) else {
            if strict {
                absent.set(true);
            }
            return false;
        };
        let (mask, n) = l.arg;
        let ask = Ask {
            e,
            code: l.code,
            arg: (mask, n & !static_cond::NOT),
            filter: l.filter.as_ref(),
        };
        let held = match b.asked(&ask, seat) {
            Some(v) => v,
            None if strict => {
                absent.set(true);
                false
            }
            None => true,
        };
        held != (n & static_cond::NOT != 0)
    };
    let mut group = |g: Group, seat: u8| {
        let own = match g {
            Group::Opponents => 1u8.checked_shl(u32::from(seat)).unwrap_or(0),
            Group::Everyone => 0,
        };
        (0..b.facts().n_seats.min(8)).fold(0u8, |m, s| m | 1 << s) & !b.facts().left & !own
    };
    let held = c.tree.holds(ctl, &mut leaf, &mut group);
    (!absent.get()).then_some(held)
}
