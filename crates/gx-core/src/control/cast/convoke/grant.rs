//! `gx-core::control::cast::convoke::grant`: static abilities granting convoke or improvise to spells their controller casts (CR 702.51a, 613.1f).

use gx_prog::casting::{Casting, MAX_PER_FACE, flag as cast_flag};
use gx_prog::costmod::{CostMod, flag as mod_flag, grant};
use gx_prog::filter::{self as pf, FilterCx};
use gx_state::{
    event::emit::Regions,
    journal::{FullLog, Journal},
    rng::ChanceSource,
    store::{ObjRef, d01_store_identity_zones::Slot, d06_layers::ChEntry},
    zone::{self, status},
};
use gx_view::ce::part::level_src;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::super::costmods::typed::{source_ctl, source_face};
use super::super::origin_sig::with_origin;
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};

/// Engine point: static convoke grants are ignored (CR 702.51a).
pub(in crate::control::cast) fn grant_ignored() -> bool {
    gx_state::mutant::on("granted-tap-pay-ignored")
}

/// Engine point: static convoke grants skip their spell filter (CR 702.51a).
pub(in crate::control::cast) fn grant_any_spell() -> bool {
    gx_state::mutant::on("granted-tap-pay-any-spell")
}

/// Engine point: static convoke grants reach every player's spells (CR 702.51a, 613.1f).
pub(in crate::control::cast) fn grant_any_controller() -> bool {
    gx_state::mutant::on("granted-tap-pay-any-controller")
}

/// Printed and granted tap-pay state for one spell: `(card, face, printed, grants)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TapPay(pub u16, pub u8, pub bool, pub u8);

impl TapPay {
    pub(crate) fn has(self, prog: &dyn Program, delve: bool) -> bool {
        self.3 != 0
            || (self.2
                && chars::casting_active(prog, self.0, self.1)
                    .any(|c| printed_tap_pay(c) || (delve && c.delve())))
    }
}

/// Whether printed casting record `c` is a convoke or improvise record
/// (CR 702.51a, 702.126a). Engine point (wrong): every such record is
/// ignored, so the spell has neither.
#[inline(always)]
fn printed_tap_pay(c: &Casting) -> bool {
    c.tap_pay() && !gx_state::mutant::on("convoke-ignored")
}

/// Active `TAP_PAY` records (printed + granted, deduplicated per CR 702.51d, 702.126c).
pub(super) fn collect(prog: &dyn Program, tp: TapPay) -> ([Casting; MAX_PER_FACE], usize) {
    let (mut recs, mut n) = ([Casting::NONE; MAX_PER_FACE], 0usize);
    let mut push = |r: Casting| {
        if !recs.get(..n).is_some_and(|s| s.contains(&r))
            && let Some(d) = recs.get_mut(n)
        {
            (*d, n) = (r, n + 1);
        }
    };
    if tp.2 {
        chars::casting_active(prog, tp.0, tp.1)
            .filter(|c| printed_tap_pay(c))
            .for_each(|&c| push(c));
    }
    let mk = |per_types, pips| Casting {
        flags: cast_flag::TAP_PAY,
        pips,
        per_types,
        ..Casting::NONE
    };
    if tp.3 & grant::CONVOKE != 0 {
        push(mk(1 << 3, [1, 1, 1, 1, 1, 0, 0, 1]));
    }
    if tp.3 & grant::IMPROVISE != 0 {
        push(mk(1, [0, 0, 0, 0, 0, 0, 0, 1]));
    }
    (recs, n)
}

fn row_grants<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn Program,
    (si, s, cf, mods, ctl): (u16, &Slot, (u16, u8), &[CostMod], u8),
    (o, ss, e, from): (ObjRef, &Slot, &ChEntry, Option<u8>),
) -> u8 {
    let mine = if ctl == ss.controller() {
        mod_flag::YOU
    } else {
        mod_flag::OPPONENTS
    };
    let (level, id, mut out) = (
        chars::level_of(prog, s.ctl_base),
        (u32::from(s.incarnation) << 16) | u32::from(si),
        0u8,
    );
    for (at, m) in mods.iter().enumerate() {
        if m.grant == 0
            || (m.flags & mine == 0 && !grant_any_controller())
            || !chars::record_active(prog, level, cf, level_src::COST_MOD, at as u8)
        {
            continue;
        }
        let mut fx = FilterCx {
            controller: ctl,
            ..FilterCx::default()
        };
        if m.filter.reads_chosen() {
            crate::chosen::set_cx(
                &mut fx,
                crate::chosen::marks_of(&crate::chosen::choices(r), id),
            );
        }
        let ok = grant_any_spell() || {
            let mut c = chars::candidate(prog, e, o.to_u32(), &m.filter, Some(ss));
            if let Some(z) = from.filter(|_| m.filter.reads_cast_from()) {
                c.sig = with_origin(c.sig, z, None);
            }
            pf::test(&m.filter, &c, &fx)
        };
        if ok && !grant_ignored() {
            out |= m.grant;
        }
    }
    out
}

/// Whether a static ability gives the spell `o` convoke, whatever its face has (CR 702.51a,
/// 611.3a). `from` is the zone it was cast from. Expects fresh `chars`.
#[cold]
#[inline(never)]
pub(crate) fn has_granted_convoke<B: ?Sized>(
    r: &Regions<'_, B>,
    v: &View<'_>,
    prog: &dyn Program,
    (o, from): (ObjRef, Option<u8>),
) -> bool {
    grants_on_stack(r, v, prog, o, from) & grant::CONVOKE != 0
}

fn grants_on_stack<B: ?Sized>(
    r: &Regions<'_, B>,
    v: &View<'_>,
    prog: &dyn Program,
    o: ObjRef,
    from: Option<u8>,
) -> u8 {
    if !prog.has_cost_mods() {
        return 0;
    }
    let (copies, mut grants) = (chars::copies(v.ce_orders), 0u8);
    let (Some(ss), Some(e)) = (
        r.slots.get(usize::from(o.slot)),
        chars::get(v, usize::from(o.slot)),
    ) else {
        return 0;
    };
    for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        let Some((s, cf, mods, ctl)) = r
            .slots
            .get(usize::from(si))
            .filter(|s| s.status & status::PHASED_OUT == 0)
            .and_then(|s| {
                let cf = source_face(prog, (copies, v), (s, si), false)?;
                let mods = prog.cost_mods(cf.0, cf.1);
                mods.iter()
                    .any(|m| m.grant != 0)
                    .then(|| source_ctl(v, (s, si), false).map(|ctl| (s, cf, mods, ctl)))
                    .flatten()
            })
        else {
            continue;
        };
        grants |= row_grants(r, prog, (si, s, cf, mods, ctl), (o, ss, &e, from));
    }
    grants
}

/// Active `TAP_PAY` records (printed + granted) for stack spell `o` (CR 702.51a).
pub fn spell_records<G: GameStore>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    o: ObjRef,
) -> ([Casting; MAX_PER_FACE], usize) {
    let Some(s) = g.regions().slots.get(usize::from(o.slot)) else {
        return ([Casting::NONE; MAX_PER_FACE], 0);
    };
    let (c, f, p) = (s.card, s.face, s.status & status::FACE_DOWN == 0);
    collect(
        prog,
        TapPay(c, f, p, grants_on_stack(&g.regions(), v, prog, o, None)),
    )
}

/// [`TapPay`] of `Cast` frame `f` (`pull`: pull `Chars` when `has_cost_mods` is set).
#[inline]
pub(super) fn frame_info<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pull: bool,
) -> Result<Option<TapPay>, StepError> {
    if (!cx.env.has_casting && !cx.env.has_cost_mods) || f.kind != FrameKind::Cast {
        return Ok(None);
    }
    if pull && cx.env.has_cost_mods {
        cx.pull(ViewId::Chars)?;
    }
    let o = super::super::obj(cx, f);
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)) else {
        return Ok(None);
    };
    let (c, fa, p) = (
        s.card,
        s.face,
        cx.env.has_casting && s.status & status::FACE_DOWN == 0,
    );
    let from = cx.read(f.at as usize + super::super::FROM, 1) as u8;
    let grants = {
        let prog = cx.env.derive.prog;
        grants_on_stack(&cx.g.regions(), &cx.d.view(), prog, o, Some(from))
    };
    Ok((p || grants != 0).then_some(TapPay(c, fa, p, grants)))
}
