//! `gx-core::control::combat::rule` the rules of the game that limit combat (CR 508.1, 509.1, 613.11).
//!
//! The rules effects are bits of the object's `chars` entry, set by the
//! layer walk's last sweep (`gx_view::chars::ch_flag`): "can't attack"
//! (CR 508.1c), "can't block" and "can't be blocked" (CR 509.1b). Each test
//! reads `Program::has_rules` first, a fact of the program, so a game with
//! no rule pays one flag per candidate. A restriction with an "unless" is
//! not a rule bit: the layer walk never builds it and [`unless`] checks its
//! "unless" here, at declaration, on the finished characteristics
//! (CR 508.1c, 509.1b, 613.4c), which a game with no such static skips on
//! `Program::has_unless_rules`. Attack requirements (CR 508.1d) are
//! `require`'s; block requirements (509.1c) are not built.
//!
//! Cost: one flag, then one `chars` entry read per candidate when a rule exists;
//! one more bool per candidate when the program has an "unless" restriction.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::Unit;
use crate::control::{Ctx, GameStore};

mod unless;

/// Per-declaration cache for [`unless`] power queries: one byte (`None`) until
/// a program carries an "unless" static.
pub(super) struct UnlessCache(Option<unless::Cache>);

impl UnlessCache {
    pub(super) const EMPTY: Self = Self(None);
}

/// Whether `u`'s `chars` entry has rule bit `bit` (never, when the program has no rule).
#[inline]
fn has<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    bit: u8,
) -> bool {
    if !cx.env.derive.prog.has_rules() {
        return false;
    }
    let v = cx.d.view();
    chars::get(&v, usize::from(u.obj.slot)).is_some_and(|e| e.flags & bit != 0)
}

/// Whether a rule lets `u`, which has defender, attack anyway (CR 702.3b,
/// 508.1a). Read only for a creature with the keyword, and never when the
/// program has no rule.
#[cold]
#[inline(never)]
pub(super) fn ignore_defender<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    cx.env.derive.prog.has_rules() && chars::ignore_defender(&cx.d.view(), usize::from(u.obj.slot))
}

/// Whether creature `u`, which `seat` controls, may attack (CR 508.1c).
#[inline]
pub(super) fn may_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
    cache: &mut UnlessCache,
) -> bool {
    let _ = seat;
    !(has(cx, u, ch_flag::CANT_ATTACK) && !requirement_wins(cx, u))
        && !unless_restricts(cx, u, ch_flag::CANT_ATTACK, cache)
}

/// Engine point (CR 101.2): wrong, a creature that must attack may attack
/// though it can't, the requirement beating the restriction.
#[inline(always)]
fn requirement_wins<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    gx_state::mutant::on("cant-yields-to-requirement") && has(cx, u, ch_flag::MUST_ATTACK)
}

/// Whether creature `u`, which `seat` controls, may block (CR 509.1): not with
/// a "can't block" bit, nor while it has unleash and a +1/+1 counter
/// (CR 702.98a).
#[inline]
pub(super) fn may_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
    cache: &mut UnlessCache,
) -> bool {
    let _ = seat;
    !has(cx, u, ch_flag::CANT_BLOCK)
        && !unless_restricts(cx, u, ch_flag::CANT_BLOCK, cache)
        && !unleash_bars(cx, u)
}

/// Whether `u` has unleash of its own and a +1/+1 counter: then it can't block (CR 702.98a). Both
/// are read as they stand, so it holds for a counter from anywhere, and for an object that got the
/// ability after it entered, as by becoming a copy (CR 707.2). An unleash that something gives is a
/// check of the granter's face. The counter is read first: a creature without one costs no more.
fn unleash_bars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    let si = usize::from(u.obj.slot);
    if !crate::chosen::counter_bars_block(cx.g, si) {
        return false;
    }
    // Engine point (wrong): the answer given as it entered bars, not the ability it has.
    let asked =
        gx_state::mutant::on("granted-unleash-mark-bars") && crate::chosen::unleash_asked(cx.g, si);
    let prog = cx.env.derive.prog;
    let f = cx.g.facts();
    let Some(slot) = f.slots.get(si) else {
        return false;
    };
    let v = cx.d.view();
    let copies = chars::copies(v.ce_orders);
    let own = asked
        || chars::ability_faces(prog, (copies, f.patches), slot, v.chars, si)
            .any(|(card, face)| prog.entry(card, face).unleash);
    own && !lost_all(cx, u)
}

/// Whether `u` has lost all abilities (CR 613.1f, 702.98a): unleash's bar is
/// one of them. Read only for a creature that has unleash and a counter. Not [`has`]: that answers false for a program
/// with no rules, and a loss of abilities is not a rule bit.
#[cold]
fn lost_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    if gx_state::mutant::on("unleash-outlives-ability") {
        return false;
    }
    let v = cx.d.view();
    chars::get(&v, usize::from(u.obj.slot)).is_some_and(|e| e.flags & ch_flag::LOST_ALL != 0)
}

/// Whether a "can't ... unless" static on `u` restricts `bit` now (CR 508.1c,
/// 509.1b): one bool for a program with no such static (`Env` reads the
/// program fact once, so no dyn call per candidate).
#[inline]
fn unless_restricts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    bit: u8,
    cache: &mut UnlessCache,
) -> bool {
    cx.env.has_unless_rules && unless::restricted(cx, u, bit, &mut cache.0)
}

/// Whether attacker `a` may be blocked by `b` (CR 509.1b, 701.54c): its own
/// "can't be blocked" bit, a "can't be blocked by ..." check that covers the
/// pair (`active`, collected once per declaration), and the Ring-bearer's
/// power restriction.
#[inline]
pub(super) fn blockable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    b: &Unit,
    bearers: &super::require::RingBearers,
    active: &super::checks::Active,
) -> bool {
    if !cx.env.derive.prog.has_rules() && !active.has_block_filters() {
        return true;
    }
    if has(cx, a, ch_flag::CANT_BE_BLOCKED) || active.blocks_forbidden(cx, a, b) {
        return false;
    }
    // CR 701.54c (level 1): a Ring-bearer can't be blocked by creatures with greater power.
    !(b.power > a.power && bearers.has(a.obj))
}

/// Whether `u` has haste for attacking while summoning sick (CR 702.10,
/// 302.6). Engine point (wrong): haste is read for tap costs only, so a sick
/// creature with haste may not attack.
#[inline(always)]
pub(super) fn hasty(u: &Unit) -> bool {
    u.any(chars::kw::HASTE) && !gx_state::mutant::on("haste-only-for-tap-costs")
}

/// Engine point (CR 302.6, 702.10b, 613.1b): wrong, a summoning-sick creature
/// that a control effect gave its controller (its slot keeps a base
/// controller) reads no haste for attacking, as if haste lifted only the
/// sickness of a creature that entered. Debug builds only.
#[cold]
#[inline(never)]
pub(super) fn taken_haste_unread<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    gx_state::mutant::on("taken-haste-unread")
        && (cx.g.regions().slots.get(usize::from(u.obj.slot)))
            .is_some_and(|s| s.ctl_base & 0xF != 0)
}
