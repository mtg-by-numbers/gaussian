//! `gx-core::control::combat::rule::unless`: a restriction with an "unless"
//! (CR 508.1c, 509.1b).
//!
//! "This creature can't attack or block unless you control another creature
//! with power 4 or greater" is not an "as long as" static: the restriction
//! always applies, and its "unless" is checked when the creature is declared
//! as an attacker (CR 508.1c) or a blocker (CR 509.1b), against the game as
//! it stands then, after every layer (CR 613.4c) — pumps and shrinks count.
//! `ce` never builds such a static
//! ([`gx_view::ce::part::static_cond::UNLESS_OTHER_POWER`]), so its `Rule`
//! parts set no `chars` bit: this module is the whole of the rule.
//!
//! Cost: nothing until a program carries one (`Program::has_unless_rules`),
//! then one face read per restricted candidate and at most one battlefield
//! segment walk per `(controller, n)` per declaration pass via [`Cache`].

use gx_state::event::emit::{class_level, is_solved};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Op, Static, static_cond, zone_bit};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::Unit;
use crate::control::{Ctx, GameStore};

/// Maximum distinct `(controller, n)` power queries cached per declaration pass.
const CACHE_CAP: usize = 8;

/// Sentinel witness values for [`Cache`]: no qualifying creature, or at least two.
const WITNESS_NONE: u16 = u16::MAX;
const WITNESS_MANY: u16 = u16::MAX - 1;

/// Per-declaration cache of `(controller, n) -> witness` for [`other_power`]:
/// `WITNESS_NONE` means zero creatures qualify, a slot index means only that
/// single slot qualifies (so it does not count as "another" for itself), and
/// `WITNESS_MANY` means two or more qualify (so every creature of that
/// controller has another qualifying creature).
///
/// Wrapped in an `Option` by [`super::UnlessCache`] so a game with
/// `has_unless_rules == false` writes only a one-byte `None` tag.
#[derive(Clone, Copy)]
pub(super) struct Cache {
    entries: [(u8, u8, u16); CACHE_CAP],
    len: u8,
}

impl Cache {
    pub(super) const EMPTY: Self = Self {
        entries: [(0, 0, WITNESS_NONE); CACHE_CAP],
        len: 0,
    };

    /// Whether `controller` controls a creature other than `mine` with finished
    /// layer-7 power at least `n`, computing once per `(controller, n)` over
    /// the battlefield segment (CR 508.1c, 509.1b, 613.4c, 702.26b).
    fn other_power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        controller: u8,
        mine: u16,
        n: u8,
    ) -> bool {
        let len = usize::from(self.len);
        for &(ctl, req, witness) in self.entries.iter().take(len) {
            if ctl == controller && req == n {
                return witness != WITNESS_NONE && witness != mine;
            }
        }
        let witness = scan_power(cx, controller, n);
        if let Some(dst) = self.entries.get_mut(len) {
            *dst = (controller, n, witness);
            self.len += 1;
        }
        witness != WITNESS_NONE && witness != mine
    }
}

/// Whether a restriction holding `bit` on `u` is not lifted (CR 508.1c,
/// 509.1b): some live "can't ... unless" static of its face (functioning on
/// the battlefield, meeting its Class level and Case solved gates, and
/// carrying a `self_only` rule part for `bit`) fails its "unless" now.
/// A face with no such static, or an object that lost all abilities
/// (CR 613.1f), restricts nothing here.
#[cold]
#[inline(never)]
pub(super) fn restricted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    bit: u8,
    cache: &mut Option<Cache>,
) -> bool {
    let prog = cx.env.derive.prog;
    let si = usize::from(u.obj.slot);
    let (slot, n_seats) = {
        let r = cx.g.regions();
        let Some(slot) = r.slots.get(si).copied() else {
            return false;
        };
        (slot, r.n)
    };
    let face = {
        let v = cx.d.view();
        chars::get(&v, si)
            .filter(|e| e.flags & ch_flag::LOST_ALL == 0)
            .and_then(|_| chars::ability_face(prog, chars::copies(v.ce_orders), &slot, v.chars, si))
    };
    let Some(at) = face else {
        return false;
    };
    fails(cx, u, bit, (at, &slot, n_seats), cache)
        || gx_state::event::emit::patch::any_part(cx.g.regions().patches_free)
            && lower_fails(cx, u, bit, (&slot, n_seats), cache)
}

/// [`restricted`] by the components under the top of the merged permanent `u` (CR 702.140e), whose slot
/// is `slot`.
#[cold]
#[inline(never)]
fn lower_fails<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    bit: u8,
    (slot, n): (&Slot, usize),
    cache: &mut Option<Cache>,
) -> bool {
    let prog = cx.env.derive.prog;
    for nth in 0.. {
        let at = {
            let v = cx.d.view();
            let patches = &*cx.g.regions().patches;
            let at = (chars::copies(v.ce_orders), patches);
            let si = usize::from(u.obj.slot);
            chars::lower_ability_faces(prog, at, slot, v.chars, si).nth(nth)
        };
        let Some(at) = at else {
            break;
        };
        if fails(cx, u, bit, (at, slot, n), cache) {
            return true;
        }
    }
    false
}

/// [`restricted`] by the statics of one face `at` of `u`.
#[inline(always)]
fn fails<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    bit: u8,
    ((card, face), slot, n_seats): ((u16, u8), &Slot, usize),
    cache: &mut Option<Cache>,
) -> bool {
    let prog = cx.env.derive.prog;
    let level = if prog.has_class_levels() {
        class_level(slot.ctl_base)
    } else {
        0
    };
    let cases = prog.has_cases();
    let solved = cases && is_solved(slot.ctl_base);
    for (i, st) in prog.statics(card, face).iter().enumerate() {
        let Ok(i) = u8::try_from(i) else {
            break;
        };
        if level != 0 && level < prog.static_min_level(card, face, i) {
            continue;
        }
        if cases && !solved && prog.static_requires_solved(card, face, i) {
            continue;
        }
        if gx_view::emblem::static_zones(st.zones, slot, prog, n_seats) & zone_bit::BATTLEFIELD == 0
        {
            continue;
        }
        if prog.static_cond(card, face, i) != static_cond::UNLESS_OTHER_POWER
            || !restricts(prog, st, bit)
        {
            continue;
        }
        // Every restriction must be obeyed on its own (CR 508.1c): one static
        // whose "unless" fails forbids the declaration, whatever the others.
        let c = cache.get_or_insert(Cache::EMPTY);
        if !c.other_power(
            cx,
            u.controller,
            u.obj.slot,
            prog.static_cond_arg(card, face, i).1,
        ) {
            return true;
        }
    }
    false
}

/// Whether static `st`'s parts include a `self_only` rule part setting `bit`
/// (CR 613.11, 508.1c, 509.1b).
fn restricts(prog: &dyn gx_view::ce::part::Program, st: &Static, bit: u8) -> bool {
    (0..st.parts).any(|k| {
        gx_view::ce::part_of(prog, st.routine, k).is_some_and(|p| {
            p.op == Op::Rule
                && p.filter.self_only
                && ((p.arg as u8) << ch_flag::RULE_SHIFT) & bit != 0
        })
    })
}

/// Walks the battlefield segment once to find whether `controller` controls
/// zero (`WITNESS_NONE`), one (`slot`), or at least two (`WITNESS_MANY`)
/// phased-in creatures with finished layer-7 power at least `n`
/// (CR 508.1c, 509.1b, 613.4c, 702.26b).
#[cold]
#[inline(never)]
fn scan_power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    controller: u8,
    n: u8,
) -> u16 {
    let n = i16::from(n);
    let mut witness = WITNESS_NONE;
    let v = cx.d.view();
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    for &si in zone::segment(r.order, r.zones, r.index, bf) {
        let idx = usize::from(si);
        let Some(s) = r.slots.get(idx) else {
            continue;
        };
        if s.incarnation == 0 || s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(&v, idx) else {
            continue;
        };
        if e.controller() == controller
            && chars::types(&e) & super::super::ty::CREATURE != 0
            && e.power >= n
        {
            if witness == WITNESS_NONE {
                witness = si;
            } else {
                return WITNESS_MANY;
            }
        }
    }
    witness
}
