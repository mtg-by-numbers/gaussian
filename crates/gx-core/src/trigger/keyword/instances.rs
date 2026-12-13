//! Instances of a signature-bit keyword on one permanent (CR 113.2c: each
//! instance of a keyword functions independently; 702.83a exalted and 702.25b
//! flanking each trigger once per instance). The signature holds one bit, so
//! the count is rebuilt here from the printed face, each layer-6 grant, and
//! each keyword counter (CR 122.1b lists exalted, not flanking).

use gx_state::event::counter::KEYWORD_FROM;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::{self, ObjRef};
use gx_view::ce::part::{Op as CeOp, copy_val, layer};
use gx_view::ce::{self, flag};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, ViewId};

use super::l6_kw::Keywords;
use super::{WardRead, ce_reaches_slot, strip_set};
use crate::control::{Ctx, GameStore, StepError};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// Most instances counted for one permanent.
const CLAMP: u8 = 15;

/// Instances of keyword `bit` on battlefield slot `si` (`e` its `chars`
/// entry, already known to have the bit): the printed one, plus each layer-6
/// grant reaching it, plus each keyword counter when `bit` is exalted,
/// replayed in layer-6 walk order so a later "loses all abilities" clears the
/// earlier ones (CR 113.2c, 113.10b, 613.1f, 613.7c).
#[cold]
#[inline(never)]
pub(crate) fn instances(rd: &WardRead<'_>, si: usize, e: &ChEntry, bit: u64) -> u8 {
    let face = copy_val::face(e.copy);
    let mut n = u32::from(
        face & copy_val::PROFILE == 0
            && rd.prog.face(copy_val::card(e.copy), face).keywords & bit != 0,
    );
    let (stripped, ns) = strip_set(rd);
    let dead = stripped.get(..ns).unwrap_or(&[]);
    let mut kw_from = 0u32;
    // CR 613.1f, 613.7: a filter read at one part sees the keyword set as the
    // layer-6 walk holds it there, not the one the walk ends with.
    let mut kws = Keywords::before(rd, e);
    for ce_e in ce::entries(rd.v) {
        if ce_e.layer != layer::L6 {
            continue;
        }
        if ce_e.flags & flag::CDA == 0 {
            n += counters(rd, si, bit, kw_from, ce_e.ts);
            kw_from = kw_from.max(ce_e.ts);
        }
        let kw = kws.at(rd, si, &ce_e);
        let Some(p) = ce::part_of(rd.prog, ce_e.routine, ce_e.part) else {
            continue;
        };
        if store::resolve(rd.slots, ObjRef::from_u32(ce_e.src)).is_some_and(|s| dead.contains(&s)) {
            continue;
        }
        match p.op {
            CeOp::RemoveAll if ce_reaches_slot(rd, &ce_e, &p, si, e, dead, kw) => {
                n = 0;
                kws.apply(&p);
            }
            CeOp::RemoveKeywords if ce_reaches_slot(rd, &ce_e, &p, si, e, dead, kw) => {
                if p.arg & bit != 0 {
                    n = 0;
                }
                kws.apply(&p);
            }
            CeOp::AddKeywords if ce_reaches_slot(rd, &ce_e, &p, si, e, dead, kw) => {
                if p.arg & bit != 0 {
                    n += 1;
                }
                kws.apply(&p);
            }
            _ => {}
        }
    }
    n += counters(rd, si, bit, kw_from, u32::MAX);
    n.min(u32::from(CLAMP)) as u8
}

/// Keyword counters of `bit` on slot `si` stamped in `lo..hi` (`hi ==
/// u32::MAX` also holds `u32::MAX`, as the layer walk does). Exalted only.
fn counters(rd: &WardRead<'_>, si: usize, bit: u64, lo: u32, hi: u32) -> u32 {
    if bit != kw::EXALTED {
        return 0;
    }
    let want = KEYWORD_FROM + bit.trailing_zeros() as u8;
    let mut total = 0u32;
    let mut cell = rd.slots.get(si).map_or(0, |s| usize::from(s.spill));
    for _ in 0..rd.spill.len() {
        let Some(c) = rd.spill.get(cell) else { break };
        let within = (lo..hi).contains(&c.stamp) || (hi == u32::MAX && c.stamp == hi);
        if (c.cell & 0xff) as u8 == want && within {
            total += c.cell >> 8;
        }
        cell = usize::from(c.next);
    }
    total
}

/// Flanking instances on the attacker in slot `slot` (CR 702.25b), at least
/// one when its chars entry holds the bit. Cold: runs per block declaration
/// only when the attacker has flanking.
#[cold]
#[inline(never)]
pub(crate) fn flanking<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: usize,
) -> Result<u8, StepError> {
    cx.pull(ViewId::Chars)?;
    let r = cx.g.regions();
    let v = cx.d.view();
    let Some(e) = chars::get(&v, slot) else {
        return Ok(0);
    };
    if !chars::has(&e, kw::FLANKING) {
        return Ok(0);
    }
    let rd = WardRead {
        slots: r.slots,
        spill: r.counter_spill,
        links: r.links,
        links_free: r.links_free,
        ce_recs: r.ce,
        locked: r.locked,
        v: &v,
        prog: cx.env.derive.prog,
        seats: r.seats,
    };
    // CR 702.25b: a mutant counts one instance, as a single signature bit would.
    if gx_state::mutant::on("flanking-one-instance") {
        return Ok(1);
    }
    // CR 113.2c: a mutant drops one instance when there are several.
    let drop = u8::from(gx_state::mutant::on("flanking-extra-instance-dropped"));
    Ok(instances(&rd, slot, &e, kw::FLANKING)
        .saturating_sub(drop)
        .max(1))
}
