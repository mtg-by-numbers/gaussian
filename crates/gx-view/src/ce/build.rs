//! `ce`'s entry builder: collects entries into a slice, marks header bits, and
//! sorts them into walk order (CR 613.3, 613.7; 06 "Data").

use super::{ID, entry_to_bytes, flag, head, part, set_u16, u16_at, u32_at};
use crate::derive::DeriveError;
use gx_state::store::d06_layers::CeEntry;

/// The sort key of walk order (613.3, 613.7). Two characteristic-defining
/// entries of one timestamp go by their sources' slots: a build numbers its
/// statics in slot order, so this is the order of `effect` there, and it stays
/// so when an entry moves with its card (`relocate`).
pub(crate) fn key(e: &CeEntry) -> (u8, u8, u32, u16, u16, u8) {
    let cda = e.flags & flag::CDA != 0;
    let slot = if cda { e.src as u16 } else { 0 };
    let (layer, class, ts) = rank(e.layer, cda, e.ts);
    (layer, class, ts, slot, e.effect, e.part)
}

/// The first keys of walk order: the layer, characteristic-defining entries
/// first (613.3), then the timestamp (613.7). Engine points (CR 613.3, 613.7):
/// a characteristic-defining entry waits for its timestamp; the newest entry
/// of a layer applies first.
#[inline(always)]
pub(crate) fn rank(layer: u8, cda: bool, ts: u32) -> (u8, u8, u32) {
    let cda = cda && !gx_state::mutant::on("cda-not-first");
    let ts = if gx_state::mutant::on("newest-effect-first") {
        u32::MAX - ts
    } else {
        ts
    };
    (layer, (!cda) as u8, ts)
}

pub(super) struct Builder<'b> {
    pub(super) out: &'b mut [u8],
    pub(super) n: usize,
    /// The [`head::special`] bits of the parts pushed (see `chars::seed`).
    pub(super) special: u32,
    /// Dynamic static condition codes (`head::dyn_code`) seen on live-zone
    /// statics during this build (CR 611.3a).
    pub(super) dyn_codes: u16,
    /// Number of layer-4 type/subtype entries pushed (gates `types_reached`).
    pub(super) l4_types: u16,
    /// Whether any pushed entry is `Op::GrantStatic` (`head::GRANTS_STATIC`).
    pub(super) grants_static: bool,
    /// Whether any pushed non-self, non-CDA layer-6 static can read another
    /// object's keyword (gates `delta::keyword_reached`).
    pub(super) has_l6_scope: bool,
    /// Whether any pushed entry is `Op::GrantKeywordsOf` (gates `delta::keyword_reached`
    /// even when no scope filter reads keywords, CR 613.8a).
    pub(super) has_l6_kw_of: bool,
    /// The pushed parts that give what the permanents of a set have: two may depend on each other (CR 613.8a).
    pub(super) sets_given: u8,
}

impl Builder<'_> {
    /// Notes a pushed part's op and layer in the header bits.
    pub(super) fn mark(
        &mut self,
        prog: &dyn crate::derive::Program,
        part: Option<&part::Part>,
        layer: u8,
    ) {
        use head::special as sp;
        let op = part.map(|p| p.op);
        if op == Some(part::Op::GrantKeywordsOf) {
            self.has_l6_kw_of = true;
        }
        if part.is_some_and(|p| {
            p.op == part::Op::GrantActivatedOf && p.arg & gx_prog::count::SET_BATTLEFIELD != 0
        }) {
            self.sets_given = self.sets_given.saturating_add(1);
        }
        if let Some(p) = part
            && crate::chars::is_basic_land_set(prog, p)
        {
            self.special |= sp::REMOVE_ALL;
        }
        self.special |= match op {
            Some(part::Op::Control) => {
                // CR 726.5: who controls it changes as the crown moves, with no other change. Engine
                // point (wrong): it stays with the monarch the Aura found.
                if part.is_some_and(|p| p.arg == part::Part::MONARCH)
                    && !gx_state::mutant::on("crown-control-not-rewalked")
                {
                    self.dyn_codes |= head::dyn_code::HOST_MONARCH;
                }
                sp::CONTROLS
                    | if layer == part::layer::L2 {
                        sp::CONTROL_ENTRY
                    } else {
                        0
                    }
            }
            Some(part::Op::RemoveAll) => sp::REMOVE_ALL,
            Some(part::Op::Copy) => sp::COPY,
            Some(o) if o.is_grant_op() => sp::GRANTS_TRIGGER,
            Some(o) if layer == part::layer::L4 && o.is_type_op() => {
                self.l4_types = self.l4_types.saturating_add(1);
                0
            }
            Some(o) if o.is_pt_count() => {
                self.dyn_codes |= part.map_or(0, amount_codes);
                0
            }
            _ => 0,
        };
        if let Some(p) = part
            && p.op == part::Op::GrantStatic
        {
            self.grants_static = true;
            self.mark_granted_static(prog, p.arg as u16);
        }
    }

    #[cold] #[inline(never)] #[rustfmt::skip]
    fn mark_granted_cond(&mut self, prog: &dyn crate::derive::Program, gs: &part::GrantedStatic<'_>) {
        use {head::{dyn_code as dc, special as sp}, part::static_cond as sc};
        if super::cond::walk_reserve(gs.cond, 0) != 0 { self.dyn_codes |= dc::bit(gs.cond); }
        let status_cond = super::cond::own_status_reads(dc::bit(gs.cond)) != 0;
        if status_cond || super::cond::filter_status(gs.cond, gs.cond_filter) { self.special |= sp::STATUS_SCOPE; }
        if matches!(gs.cond, sc::HOST_MATCHES | sc::SOURCE_MATCHES) && gs.cond_filter.is_some_and(|f| super::history::reads_history(prog, f)) {
            self.dyn_codes |= dc::TURN_HISTORY;
        }
    }
    #[cold] #[inline(never)] #[rustfmt::skip]
    fn mark_granted_static(&mut self, prog: &dyn crate::derive::Program, routine: u16) {
        use {gx_state::event::facet as fc, head::{dyn_code as dc, special as sp}};
        let Some(gs) = prog.granted_static(routine) else { return };
        if gs.cond != part::static_cond::NONE { self.mark_granted_cond(prog, &gs); }
        for j in 0..gs.parts {
            let Some(gp) = super::part_of(prog, routine, j) else { continue };
            if gp.op != part::Op::GrantStatic { self.mark(prog, Some(&gp), gp.layer); }
            if gp.op.is_pt_count() && gp.arg & part::COUNT_UNTAPPED != 0 { self.special |= sp::STATUS_SCOPE; }
            let Some(f) = prog.part_filter(routine, j) else { continue };
            if f.self_reads & (fc::TAPPED | fc::COMBAT) != 0 { self.special |= sp::STATUS_SCOPE; }
            if super::history::reads_history(prog, f) { self.dyn_codes |= dc::TURN_HISTORY; }
            if f.reads_worn() || f.reads_host() || f.reads_blocked_by() || f.holds(gx_prog::filter::atom::CONTROLLER_HAS) { self.special |= sp::WORN_SCOPE | sp::FULL_WALK_ANY; }
        }
    }

    pub(super) fn push(&mut self, e: CeEntry) -> Result<(), DeriveError> {
        let at = CeEntry::SIZE * self.n;
        let dst = self
            .out
            .get_mut(at..at + CeEntry::SIZE)
            .ok_or(DeriveError::Capacity(ID))?;
        dst.copy_from_slice(&entry_to_bytes(&e));
        if e.flags & flag::FULL_WALK != 0 {
            self.special |= head::special::FULL_WALK_ANY;
        }
        self.n += 1;
        Ok(())
    }

    /// [`sort`] of the entries pushed.
    pub(super) fn sort(&mut self) {
        sort(self.out, self.n);
    }
}

/// Inline walk-order key read directly from a 32-byte encoded `CeEntry`
/// (offsets match [`super::entry_to_bytes`]: `src` 0..4, `ts` 4..8, `part` 14,
/// `layer` 15, `flags` 24, `effect` 28..30).
#[inline(always)]
fn key_bytes(b: &[u8]) -> (u8, u8, u32, u16, u16, u8) {
    let layer = b.get(15).copied().unwrap_or(0);
    let cda = b.get(24).copied().unwrap_or(0) & flag::CDA != 0;
    let ts = u32_at(b, 4);
    let slot = if cda { u16_at(b, 0) } else { 0 };
    let effect = u16_at(b, 28);
    let part = b.get(14).copied().unwrap_or(0);
    let (layer, class, ts) = rank(layer, cda, ts);
    (layer, class, ts, slot, effect, part)
}

/// Puts the first `n` entries of `out` in walk order and numbers them:
/// an insertion sort, entries are few (S/2 at most).
pub(super) fn sort(out: &mut [u8], n: usize) {
    for i in 1..n {
        let mut j = i;
        while j > 0 {
            let (lo, hi) = out.split_at_mut(CeEntry::SIZE * j);
            let (Some(a), Some(b)) = (
                lo.get_mut(CeEntry::SIZE * (j - 1)..),
                hi.get_mut(..CeEntry::SIZE),
            ) else {
                break;
            };
            if key_bytes(a) <= key_bytes(b) {
                break;
            }
            a.swap_with_slice(b);
            j -= 1;
        }
    }
    // `CeEntry.order` sits at byte offset 20 (two LE bytes).
    for i in 0..n {
        set_u16(out, CeEntry::SIZE * i + 20, i as u16);
    }
}

/// The wake bits of counted size `p` ([`part::Part::seat_codes`]): it moves with what it reads
/// that is no card or permanent (CR 611.3a, 604.3).
fn amount_codes(p: &part::Part) -> u16 {
    // Engine points (wrong): a static's size by commander casts, or a defining one by a tally,
    // or one by another amount, stays what it was.
    if gx_state::mutant::on("commander-casts-static-not-rewalked")
        || p.cda && gx_state::mutant::on("size-tally-not-rewalked")
        || gx_prog::count::amount_of(p.arg) != 0 && gx_state::mutant::on("size-amount-not-rewalked")
    {
        return 0;
    }
    p.seat_codes()
}
