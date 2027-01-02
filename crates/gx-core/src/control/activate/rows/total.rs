//! `gx-core::control::activate::rows::total`: whether a step of a payment could change a total of power
//! that a mana ability asks for (CR 208.1, 601.2g, 602.5b, 613.4).
//!
//! A payment gives permanents up and brings none. So a total is moved by the powers that leave: it falls
//! by those above 0 and rises by those below. A counter that moves could change any of them. A size that
//! an effect works out from the board (CR 604.3, 613.4c) could change with every step, up too: there
//! nothing is told. Every other effect on a size ends or begins with an open step ([`super::closed`]),
//! after which the table is built again.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::op::spec::facet;
use gx_prog::part::Does;
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::static_cond::zone_bit;
use gx_prog::touch::{SIZE, Touch};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::Op;
use gx_view::derive::Buffer;
use gx_view::{ce, chars};

use super::super::super::question::hand::{has, mark};
use super::super::super::question::packed::fixed;
use super::super::super::question::steady::{PAYS, off::by_part};
use super::super::costs::pick;
use super::super::{Ctx, GameStore, SLOT_WORDS};
use super::closed::Board;

/// What could change the total of `l`, a `REQUIRES_POWER_SUM`.
pub(in crate::control) fn reads<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
) -> Touch {
    l.filter.touch(zone_bit::BATTLEFIELD).and(sizes(cx))
}

/// Whether a size is worked out from the board (CR 604.3, 613.4c).
pub(in crate::control) fn counted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    ce::entries(&v).any(|e| {
        let part = prog.part(e.routine, e.part);
        part.is_none_or(|p| p.op.is_pt_count() || p.op == Op::GrantStatic)
    })
}

/// Whether each such size only falls as permanents leave or are tapped: it adds up some that are on the battlefield.
pub(in crate::control) fn sinks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> bool {
    use gx_prog::count;
    const OF: u64 =
        0xffff | count::REL_HOST | count::COUNT_OTHER_SOURCE | count::COUNT_UNTAPPED | 0xffff << 32;
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    ce::entries(&v).all(|e| {
        prog.part(e.routine, e.part).is_some_and(|p| {
            let falls = p.p >= 0 && p.t >= 0 && p.ext == 0 && p.arg & !OF == 0;
            p.op != Op::GrantStatic && (!p.op.is_pt_count() || falls)
        })
    })
}

/// Whether [`sinks`] holds, and no effect is on the objects that are tapped or have some size (CR 611.3a).
pub(super) fn shrinks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    let moved = Touch::of(facet::TAPPED | SIZE);
    let mut all = ce::entries(&v).filter_map(|e| prog.part_filter(e.routine, e.part));
    sinks(cx) && !all.any(|f| f.moved_by(moved))
}

/// Whether `ab` of the object at `at` reads a size as it is activated or resolves. A total that is too small
/// and stays so as `gone`, a change and the objects that could leave, comes about is none (CR 602.5b).
pub(super) fn sized<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    gone: &(Touch, [u32; SLOT_WORDS]),
) -> bool {
    !fixed(ab)
        || ab.costs.iter().any(|l| {
            by_part(l) != 0
                || l.part().does == Does::Test
                    && l.touch().facets & SIZE != 0
                    && !short(cx, at, l, gone)
        })
}

/// Whether the total of `l` is too small and no step that `gone` tells of brings it up: each size that is worked
/// out only falls ([`sinks`]), and what leaves takes its own power away.
fn short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    l: &Leg,
    (does, gone): &(Touch, [u32; SLOT_WORDS]),
) -> bool {
    // Engine point (CR 602.5b, wrong): a total that is too small could grow as permanents are tapped.
    super::reads::of_total(l)
        && !gx_state::mutant::on("total-of-power-short-in-doubt")
        && does.facets & facet::COUNTERS == 0
        && !l.filter.moved_by(*does)
        && sinks(cx)
        && range(cx, at, l, gone).1 < i64::from(l.n)
}

/// Whether each such size counts permanents and cards of graveyards by what they are: no tap and no mana
/// changes it (CR 604.3, 613.4c).
fn seen_as_it_lies<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> bool {
    use gx_prog::count;
    const OF: u64 = 0xffff | count::REL_HOST | count::COUNT_YARDS | count::COUNT_OTHER_SOURCE;
    const EXT: u16 = count::EXT_FLAGS | count::EXT_DISTINCT_TYPES | count::EXT_FORM;
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    !ce::tap_scoped(&v, prog)
        && ce::entries(&v).all(|e| {
            prog.part(e.routine, e.part).is_some_and(|p| {
                let plain = p.ext & EXT == 0 && p.arg & !(OF | 0xffff << 32) == 0;
                p.op != Op::GrantStatic && (!p.op.is_pt_count() || plain)
            })
        })
}

/// What could change the power of a permanent.
pub(super) fn sizes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> Touch {
    if counted(cx) {
        if seen_as_it_lies(cx) {
            Touch::ALL.but(PAYS.facets)
        } else {
            Touch::ALL
        }
    } else {
        Touch::of(facet::COUNTERS)
    }
}

/// Whether a step of this payment could change condition `l`, a `REQUIRES_POWER_SUM` of the object at
/// `at`, which holds now or not (`now`).
pub(super) fn changes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    (l, now): (&Leg, bool),
    b: &Board,
) -> bool {
    if !now && short(cx, at, l, &(b.does, b.gone)) {
        return false;
    }
    if reads(cx, l).but(facet::ZONE).meets(b.does) {
        return true;
    }
    if !b.leaves || trial::forgets(Forgets::Leaving) {
        return false;
    }
    let (least, most) = range(cx, at, l, &b.gone);
    let need = i64::from(l.n);
    if now { least < need } else { most >= need }
}

/// The least and the most that the total of `l` can be once some of `gone` have left.
fn range<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    l: &Leg,
    gone: &[u32; SLOT_WORDS],
) -> (i64, i64) {
    // The same permanents as a count of them takes.
    let each = Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 1,
        filter: l.filter,
    };
    let mut set = [0; SLOT_WORDS];
    pick::each_unordered(cx, &each, (seat, slot, false, None, None), |s| {
        mark(&mut set, s);
        true
    });
    let v = cx.d.view();
    let mut all = (0, 0);
    for s in (0..SLOT_WORDS as u16 * 32).filter(|&s| has(&set, s)) {
        let power = i64::from(chars::power(&v, s.into()).unwrap_or(0));
        let leaves = has(gone, s);
        all.0 += if leaves { power.min(0) } else { power };
        all.1 += if leaves { power.max(0) } else { power };
    }
    all
}
