//! `gx-core::control::choose::rule`: what the picks of a `SET` choice must have in common or add up
//! to (CR 608.2d): "creatures with different powers", "cards with different names", "with total mana
//! value 4 or less".
//!
//! `CHOOSE_HAND` in the `AMONG` mode names the rule (`gx_prog::op::choose_hand::rule`), [`set`] writes
//! it into the frame's `filter`, and [`fits`] offers a candidate only while it and the picks keep the
//! rule. So every list the text allows can be picked and no other: a group with different values is
//! one in any order, and a total within the limit is reached by its lowest numbers first. The picks
//! wait in the frame, so an object's values are those the game has while the question is open.
//!
//! Cost: one read of the frame for each marked candidate of a `SET` choice; with a rule, one entry
//! for each pick more. Nothing on any other choice.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).

use gx_prog::filter::atom;
use gx_prog::op::choose_hand::rule;
use gx_prog::table::name::shares;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::chars::{self, count::prop_of};
use gx_view::derive::View;

use super::{FILTER, SET, byte};
use crate::control::{Ctx, GameStore, StepError};

/// Writes rule `w` into the frame at `at`.
pub(crate) fn set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    w: u16,
) -> Result<(), StepError> {
    cx.set(usize::from(at) + FILTER, 2, u64::from(w))
}

/// Whether the `SET` frame at `at` caps a signed total (power, CR 107.1b): an object over the
/// limit alone may still fit once a negative-power pick lowers the sum, so what fits at the start
/// cannot cap the number of picks.
#[inline]
pub(super) fn signed_total<G: EmitStore>(g: &mut G, at: usize) -> bool {
    let w = u16::from_le_bytes([byte(g, at + FILTER), byte(g, at + FILTER + 1)]);
    w & rule::KIND == rule::TOTAL_POWER
}

/// Whether slot `i` and the picks of the `SET` frame at `at` keep its rule.
#[inline]
pub(super) fn fits<G: EmitStore>(g: &mut G, v: &View<'_>, at: usize, i: usize) -> bool {
    let w = u16::from_le_bytes([byte(g, at + FILTER), byte(g, at + FILTER + 1)]);
    w == 0 || keeps(g, v, at, (w, i))
}

/// Whether `f` holds for each slot picked in the frame at `at`, but for `i`.
fn all_picks<G: EmitStore>(
    g: &mut G,
    at: usize,
    i: usize,
    mut f: impl FnMut(&mut G, usize) -> bool,
) -> bool {
    let s = g.regions().slots.len();
    (0..s).all(|j| j == i || byte(g, at + SET + j / 8) >> (j % 8) & 1 == 0 || f(g, j))
}

/// [`fits`] for the rule `w`. A library search for cards with different names asks it too.
#[cold]
#[inline(never)]
pub(super) fn keeps<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    at: usize,
    (w, i): (u16, usize),
) -> bool {
    // Engine point `pick-rule-ignored`: any objects fit together.
    if gx_state::mutant::on("pick-rule-ignored") {
        return true;
    }
    let (kind, most) = rule::unpack(w);
    // CR 208.3: a card that is no permanent has the power printed on it, a Vehicle's too.
    let out = |g: &mut G, j: usize| {
        let field = zone::battlefield(g.regions().n);
        g.regions().slots.get(j).is_some_and(|s| s.zone != field)
    };
    let of = |g: &mut G, j: usize, p: u8| match chars::get(v, j) {
        Some(e) if p == atom::POWER && out(g, j) => i32::from(e.power),
        Some(e) => prop_of(&e, p),
        None => 0,
    };
    let name = |j: usize| chars::get(v, j).map_or(0, |e| e.name);
    if kind == rule::DIFFERENT_NAME {
        // CR 201.2b: different names are names: an object with none (708.2a) is in no such group.
        return name(i) != 0 && all_picks(g, at, i, |_, j| !shares(name(j), name(i)));
    }
    let prop = match kind {
        rule::DIFFERENT_POWER | rule::TOTAL_POWER => atom::POWER,
        _ => atom::MANA_VALUE,
    };
    let own = of(g, i, prop);
    if matches!(kind, rule::DIFFERENT_POWER | rule::DIFFERENT_MANA_VALUE) {
        return all_picks(g, at, i, |g, j| of(g, j, prop) != own);
    }
    let mut sum = own;
    all_picks(g, at, i, |g, j| {
        sum = sum.saturating_add(of(g, j, prop));
        true
    });
    sum <= most
}
