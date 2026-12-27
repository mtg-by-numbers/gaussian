//! `gx-view::chars::scope::compound`: a static ability's condition as the walk asks it (CR
//! 611.3a, 613.6), and the `COMPOUND` condition, a tree of the others (CR 608.2c, 109.5).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Static conditions").

use super::Walk;
use crate::ce::part::static_cond;
use gx_prog::cond_tree::Group;
use gx_prog::filter::Filter;
use gx_state::store::d06_layers::CeEntry;

/// One condition code with its argument and filter, asked for the static of entry `e`.
pub(in crate::chars) struct Ask<'a> {
    pub e: &'a CeEntry,
    pub code: u8,
    /// `(mask, n)`, without the flag of a negation.
    pub arg: (u16, u8),
    pub filter: Option<&'a Filter>,
}

impl Walk<'_, '_> {
    /// Whether the condition tree of entry `e` holds for the effect's controller `ctl`. "Some
    /// player" asks what stands under it of each player of the group still in the game (CR
    /// 800.4a). A row without its tree holds nothing.
    #[cold]
    #[inline(never)]
    pub(super) fn compound_holds(&self, e: &CeEntry, ctl: u8) -> bool {
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return false;
        };
        let (card, face) = crate::ce::statics::entry_face(self.f, self.prog, slot, e);
        let tree = self
            .prog
            .static_cond_tree(card, face, (e.reserve >> 8) as u8);
        let Some(c) = tree else {
            return false;
        };
        let mut leaf = |k: u8, seat: u8| {
            c.leaves.get(usize::from(k)).is_some_and(|l| {
                let (mask, n) = l.arg;
                let ask = Ask {
                    e,
                    code: l.code,
                    arg: (mask, n & !static_cond::NOT),
                    filter: l.filter.as_ref(),
                };
                self.asked(&ask, seat) != (n & static_cond::NOT != 0)
            })
        };
        let mut group = |g: Group, seat: u8| {
            let own = match g {
                Group::Opponents => 1u8.checked_shl(u32::from(seat)).unwrap_or(0),
                Group::Everyone => 0,
            };
            (0..self.f.n_seats.min(8)).fold(0u8, |m, s| m | 1 << s) & !self.f.left & !own
        };
        c.tree.holds(ctl, &mut leaf, &mut group)
    }
}
