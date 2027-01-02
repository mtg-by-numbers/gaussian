//! `gx-core::control::choose::rule`: what the picks of a `SET` choice must have in common or add up
//! to (CR 608.2d): "creatures with different powers", "cards with different names", "with total mana
//! value 4 or less", "a card of each card type".
//!
//! `CHOOSE_HAND` in the `AMONG` mode names the rule (`gx_prog::op::choose_hand::rule`), [`set`] writes
//! it into the frame's `filter`, and [`fits`] offers a candidate only while it and the picks keep the
//! rule. So every list the text allows can be picked and no other: a group with different values is
//! one in any order, and a total within the limit is reached by its lowest numbers first. The picks
//! wait in the frame, so an object's values are those the game has while the question is open.
//!
//! What the objects that pay one part of a cost must have in common is here too ([`together`]).
//!
//! Cost: one read of the frame for each marked candidate of a `SET` choice; with a rule, one entry
//! for each pick more. Nothing on any other choice.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).

use gx_prog::filter::atom;
use gx_prog::op::choose_hand::rule;
use gx_prog::part::{Part, flag};
use gx_prog::table::name::shares;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::chars::{self, count::prop_of};
use gx_view::derive::View;

use super::{FILTER, SET, byte};
use crate::control::activate::SLOT_WORDS;
use crate::control::combat::{SlotSet, members};
use crate::control::{Ctx, GameStore, StepError};

/// Whether the objects in slots `i` and `j` go together as part `p` of a cost asks of every two that pay it
/// (`gx_prog::part::flag::TOGETHER`); of one alone, whether it can be in such a group. Expects `chars` pulled.
pub(crate) fn together<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    p: Part,
    (i, j): (usize, usize),
) -> bool {
    // Engine point `cost-group-ignored` (CR 118.3): wrong, any objects go together.
    if gx_state::mutant::on("cost-group-ignored") {
        return true;
    }
    let name = |i: usize| chars::get(v, i).map_or(0, |e| e.name);
    let r = g.regions();
    let owner = |i: usize| r.slots.get(i).map(Slot::owner);
    match p.flags & flag::TOGETHER {
        flag::DIFFERENT_NAMES => name(i) != 0 && (i == j || !shares(name(i), name(j))),
        flag::SAME_NAME => shares(name(i), name(j)),
        flag::ONE_OWNER => owner(i) == owner(j),
        _ => false,
    }
}

/// The objects of `set` that, each with those `taken`, are among `n` of `set` that go together ([`together`]).
pub(crate) fn completes<G: EmitStore>(
    g: &mut G,
    v: &View<'_>,
    (p, n): (Part, u32),
    (set, taken): (&SlotSet, &SlotSet),
) -> SlotSet {
    let mut left = *set;
    left.iter_mut().zip(taken).for_each(|(w, t)| *w &= !t);
    for t in members(taken, 0) {
        left = beside(g, v, p, (&left, t));
    }
    let more = n.saturating_sub(taken.iter().map(|w| w.count_ones()).sum());
    let mut out = [0; SLOT_WORDS];
    let fits = |g: &mut G, i: usize| {
        let rest = beside(g, v, p, (&left, i));
        some(g, v, p, (&rest, more - 1))
    };
    for i in members(&left, 0) {
        if more != 0
            && together(g, v, p, (i, i))
            && fits(g, i)
            && let Some(w) = out.get_mut(i / 32)
        {
            *w |= 1 << (i % 32);
        }
    }
    out
}

/// Those of `set` that go together with the object in slot `i`, but for itself.
fn beside<G: EmitStore>(g: &mut G, v: &View<'_>, p: Part, (set, i): (&SlotSet, usize)) -> SlotSet {
    let mut out = *set;
    for j in members(set, 0) {
        if (i == j || !together(g, v, p, (i, j)))
            && let Some(w) = out.get_mut(j / 32)
        {
            *w &= !(1 << (j % 32));
        }
    }
    out
}

/// Whether some `n` of `set` go together. A program has no part with more than four ([`Part`]'s compiler).
fn some<G: EmitStore>(g: &mut G, v: &View<'_>, p: Part, (set, n): (&SlotSet, u32)) -> bool {
    if set.iter().map(|w| w.count_ones()).sum::<u32>() < n {
        return false;
    }
    n == 0
        || members(set, 0).any(|i| {
            let rest = beside(g, v, p, (set, i));
            together(g, v, p, (i, i)) && some(g, v, p, (&rest, n - 1))
        })
}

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

/// Whether pick `k` finds a card type of its own among its types `of[k]`: a free one, or one whose holder in
/// `held` finds another (CR 608.2d). `seen`: the types already asked for.
fn stands(of: &[u16; 16], held: &mut [Option<usize>; 16], k: usize, seen: &mut u16) -> bool {
    (0..16).any(|t| {
        if of.get(k).is_none_or(|m| m & !*seen & (1 << t) == 0) {
            return false;
        }
        *seen |= 1 << t;
        // Engine point `card-type-first-kept` (CR 608.2d): wrong, a pick keeps the first type it stood for.
        let moves = !gx_state::mutant::on("card-type-first-kept");
        let free = match held.get(t).copied().flatten() {
            Some(other) => moves && stands(of, held, other, seen),
            None => true,
        };
        if free && let Some(h) = held.get_mut(t) {
            *h = Some(k);
        }
        free
    })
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
    if kind == rule::EACH_CARD_TYPE {
        // Engine point `permanent-type-any` (CR 110.4): wrong, kindred, instant and sorcery count too.
        let permanent = most != 0 && !gx_state::mutant::on("permanent-type-any");
        let mask = if permanent {
            atom::PERMANENT_TYPES
        } else {
            u32::MAX
        };
        let types = |j: usize| {
            chars::get(v, j).map_or(0, |e| {
                (chars::sig::type_bits(u128::from_le_bytes(e.signature)) & mask) as u16
            })
        };
        let (mut of, mut n) = ([types(i); 16], 1);
        let room = all_picks(g, at, i, |_, j| {
            n += 1;
            of.get_mut(n - 1).map(|t| *t = types(j)).is_some()
        });
        let mut held = [None; 16];
        return room && (0..n).all(|k| stands(&of, &mut held, k, &mut 0));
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
