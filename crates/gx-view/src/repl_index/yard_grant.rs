//! Static abilities granting dredge to land cards in their controller's
//! graveyard (CR 702.52a, 113.10, 611.3a).

use super::{ReplDef, build, class, everywhere, filter, flags, put_u16, routine, u16_at};
use crate::ce::part::Program;
use crate::derive::Facts;
use gx_state::event::EventKind;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

/// Affected filter code for a static granting dredge to graveyard land cards (CR 702.52a).
pub use super::filter::GRANT_GRAVEYARD_LAND;
const TYPE_LAND: u16 = 1 << 8;

#[inline]
pub const fn is_grant(def: &ReplDef) -> bool {
    def.affected == GRANT_GRAVEYARD_LAND && everywhere::is_dredge(def.routine)
}

#[inline]
pub(super) fn outlives_source() -> bool {
    gx_state::mutant::on("granted-dredge-outlives-source")
}

#[inline]
fn opp_yard() -> bool {
    gx_state::mutant::on("granted-dredge-opponent-yard")
}

/// Active graveyard-land dredge N per seat (`0` = none).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct YardGrants([u8; 8]);

impl YardGrants {
    pub const EMPTY: Self = Self([0; 8]);

    pub fn mask(&self) -> u8 {
        self.0
            .iter()
            .enumerate()
            .fold(0, |m, (s, &v)| m | (u8::from(v != 0) << s))
    }

    pub fn sig(&self) -> u16 {
        if self.0 == [0; 8] {
            return 0;
        }
        let h = self.0.iter().fold(0x811C_9DC5u32, |h, &v| {
            (h ^ u32::from(v)).wrapping_mul(0x0100_0193)
        });
        ((h ^ (h >> 16)) as u16).max(1)
    }

    #[inline]
    pub fn changed(&self, buf: &[u8], at: usize) -> bool {
        buf.get(at).copied().unwrap_or(0) != self.mask() || u16_at(buf, at + 1) != self.sig()
    }

    #[inline]
    pub fn write(&self, buf: &mut [u8], at: usize) {
        if let Some(x) = buf.get_mut(at) {
            *x = self.mask();
        }
        put_u16(buf, at + 1, self.sig());
    }

    fn set(&mut self, seat: usize, n: u8) {
        if let Some(s) = self.0.get_mut(seat)
            && (*s == 0 || n < *s)
        {
            *s = n;
        }
    }
}

fn off_bf_ok(ch: &[u8], si: usize, sl: &Slot) -> bool {
    sl.zone != zone::NONE
        && sl.status & (status::FACE_DOWN | status::PHASED_OUT) == 0
        && crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL == 0
}

pub fn has_grant_def(
    p: &dyn Program,
    f: &Facts<'_>,
    (ch, cp): (&[u8], bool),
    si: usize,
    sl: &Slot,
) -> bool {
    if !p.has_yard_grants() {
        return false;
    }
    if build::visible(p, f, ch, si, sl) {
        return build::piled_defs(p, (cp, f.patches), sl, ch, si).any(is_grant);
    }
    outlives_source()
        && off_bf_ok(ch, si, sl)
        && build::slot_defs(p, cp, sl, ch, si).iter().any(is_grant)
}

#[inline]
fn collect_slot(
    (p, f): (&dyn Program, &Facts<'_>),
    (ch, cp): (&[u8], bool),
    (bf, off): (u8, bool),
    (si, sl): (usize, &Slot),
    out: &mut YardGrants,
) {
    if build::visible(p, f, ch, si, sl) {
        let mut ctl = None;
        for d in build::piled_defs(p, (cp, f.patches), sl, ch, si).filter(|d| is_grant(d)) {
            let c = *ctl.get_or_insert_with(|| {
                if sl.zone == bf {
                    crate::chars::entry_at(ch, si).controller()
                } else {
                    sl.owner()
                }
            });
            out.set(usize::from(c), everywhere::dredge_n(d.routine) as u8);
        }
    } else if off && off_bf_ok(ch, si, sl) {
        for d in build::slot_defs(p, cp, sl, ch, si)
            .iter()
            .filter(|d| is_grant(d))
        {
            out.set(
                usize::from(sl.owner()),
                everywhere::dredge_n(d.routine) as u8,
            );
        }
    }
}

/// Collects active graveyard-land dredge grants across battlefield and command zone.
pub fn collect(p: &dyn Program, f: &Facts<'_>, (ch, cp): (&[u8], bool)) -> YardGrants {
    if !p.has_yard_grants() {
        return YardGrants::EMPTY;
    }
    let (mut out, bf) = (YardGrants::EMPTY, zone::battlefield(f.n));
    if outlives_source() {
        for (si, sl) in f.slots.iter().enumerate().take(f.slot_high) {
            collect_slot((p, f), (ch, cp), (bf, true), (si, sl), &mut out);
        }
    } else {
        for z in [bf, zone::command(f.n)] {
            for &raw in zone::segment(f.order, f.zones, f.index, z) {
                if let Some(sl) = f.slots.get(usize::from(raw)) {
                    collect_slot(
                        (p, f),
                        (ch, cp),
                        (bf, false),
                        (usize::from(raw), sl),
                        &mut out,
                    );
                }
            }
        }
    }
    out
}

#[inline]
pub fn in_granted_yard(mask: u8, sl: &Slot) -> bool {
    mask != 0
        && sl.zone == zone::graveyard(usize::from(sl.owner()))
        && (mask & (1u8 << sl.owner()) != 0 || opp_yard())
}

#[inline]
fn land_in_yard(ch: &[u8], si: usize, sl: &Slot) -> bool {
    sl.zone == zone::graveyard(usize::from(sl.owner()))
        && sl.status & (status::TOKEN | status::COPY | status::FACE_DOWN | status::PHASED_OUT) == 0
        && crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL == 0
        && (crate::chars::types(&crate::chars::entry_at(ch, si)) & TYPE_LAND != 0
            || gx_state::mutant::on("granted-dredge-nonland"))
}

#[inline]
pub fn lists_yard(mask: u8, ch: &[u8], si: usize, sl: &Slot) -> bool {
    in_granted_yard(mask, sl) && land_in_yard(ch, si, sl)
}

pub fn def_for(grants: &YardGrants, ch: &[u8], si: usize, sl: &Slot) -> Option<ReplDef> {
    if !land_in_yard(ch, si, sl) {
        return None;
    }
    let own = grants.0.get(usize::from(sl.owner())).copied().unwrap_or(0);
    let n = if own != 0 {
        own
    } else if opp_yard() {
        grants.0.into_iter().find(|&v| v != 0)?
    } else {
        return None;
    };
    Some(ReplDef {
        kind: EventKind::Draw,
        zq: 0,
        qualifier: 0,
        class: class::OTHER,
        flags: flags::OPTIONAL,
        routine: routine::code(routine::ZONE_REPL, routine::DREDGE | u16::from(n)),
        affected: filter::GRAVEYARD_OWNER,
        source: filter::ANY,
    })
}
