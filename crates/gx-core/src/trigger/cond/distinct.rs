//! An intervening "if" on how many different values the objects of a set have (CR 603.4):
//! powers (CR 208.1), card types (CR 205.2a) or names (CR 201.2), counted as a resolving
//! `COUNT_DISTINCT` counts them (`crate::exec::query`).
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::filter::FilterCx;
use gx_prog::spell::{Cond, cond};
use gx_state::event::EmitStore;
use gx_view::chars::sig;
use gx_view::derive::{Program, View};

/// The most different powers or names told apart; no card asks for more than seven.
const MOST: usize = 64;

/// Whether the number of different values `c` asks for, among the objects its filter names,
/// compares with its value.
#[cold]
#[inline(never)]
pub(super) fn holds<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    c: &Cond,
    cx: &FilterCx,
) -> bool {
    let mut seen = [0u32; MOST];
    let (mut n, mut types) = (0usize, 0u32);
    // Engine point (CR 603.4): counts the objects, not their different values.
    let every = gx_state::mutant::on("distinct-if-counts-objects");
    super::each_passing(g, v, prog, &c.filter, cx, |_, e| {
        let value = match c.kind {
            cond::DISTINCT_TYPES => {
                types |= sig::type_bits(u128::from_le_bytes(e.signature));
                return;
            }
            // CR 201.2: an object with no name shares none and adds none.
            cond::DISTINCT_NAMES if e.name == 0 => return,
            cond::DISTINCT_NAMES => e.name,
            _ => u32::from(e.power as u16),
        };
        if !every && seen.iter().take(n).any(|&x| x == value) {
            return;
        }
        if let Some(cell) = seen.get_mut(n) {
            *cell = value;
            n += 1;
        }
    });
    let n = if c.kind == cond::DISTINCT_TYPES {
        types.count_ones() as usize
    } else {
        n
    };
    super::compare(n as i32, c.cmp, c.value)
}
