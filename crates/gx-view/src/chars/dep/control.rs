//! Layer 2 dependency provider (CR 613.8a, 613.1b):
//! - Case A: a static control entry reads its source's controller ("you" in
//!   its output, its filter, or a walk-time `CITYS_BLESSING` condition), and
//!   another control entry can give that source a different controller.
//! - Case B: a control entry whose scope filters by candidate controller (and
//!   has no fixed member set from an earlier layer) changes membership on some
//!   battlefield permanent when another control entry changes that permanent's
//!   controller.
//! - Case C: a control entry gated by `CONTROLS_AT_LEAST` counts the
//!   permanents its controller controls, so another control entry that moves
//!   one of them changes whether the gated entry's effect exists (CR 611.3a).

use super::{Entry, MAX, trial};
use crate::ce::NO_RECORD;
use crate::ce::part::{Op, Part, Rel, static_cond};
use crate::chars::{ChEntry, Walk, effect_controller, set_field, sig, sig_of};
use crate::derive::{self, DeriveError, seat_bit};
use gx_prog::filter::{Filter as ProgFilter, patch, sig as pf_sig};
use gx_state::event::emit::ce_scope;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::{self, status};

/// Whether program filter `pf` reads the effect controller ("you").
fn pf_reads_you(pf: Option<&ProgFilter>) -> bool {
    pf.is_some_and(|f| {
        f.clauses.iter().take(usize::from(f.n)).any(|c| {
            matches!(
                c.patch,
                patch::CTRL_EQ | patch::CTRL_NE | patch::OWNER_EQ | patch::OWNER_NE
            )
        })
    })
}

/// Whether program filter `pf` reads the candidate's controller.
fn pf_reads_cand_ctl(pf: Option<&ProgFilter>) -> bool {
    pf.is_some_and(|f| {
        f.clauses.iter().take(usize::from(f.n)).any(|c| {
            matches!(c.patch, patch::CTRL_EQ | patch::CTRL_NE)
                || (c.mask >> pf_sig::CTL) & 0xff != 0
        })
    })
}

/// How static control entry `e` reads its source's controller (CR 613.8a).
#[derive(PartialEq)]
enum SourceRead {
    /// Not at all.
    No,
    /// Only through a walk-time `CITYS_BLESSING` condition: a different
    /// controller matters only if its blessing status differs.
    Blessing,
    /// Its output uses `EFFECT_CONTROLLER`, its scope filter reads "you", or
    /// another walk-time condition in `reserve` counts the controller's board.
    Controller,
}

/// How static control entry `e` reads its source's controller (CR 613.8a).
fn reads_source_controller(e: &CeEntry, p: &Part, pf: Option<&ProgFilter>) -> SourceRead {
    use crate::ce::part::static_cond;
    if e.record != NO_RECORD {
        return SourceRead::No;
    }
    if p.arg == Part::EFFECT_CONTROLLER
        || p.filter.ctl != Rel::Any
        || pf_reads_you(pf)
        || (e.reserve != 0 && e.reserve as u8 != static_cond::CITYS_BLESSING)
    {
        SourceRead::Controller
    } else if e.reserve != 0 {
        SourceRead::Blessing
    } else {
        SourceRead::No
    }
}

/// Whether static control entry `e` reads its source's controller at all
/// (for `ce::delta::control_reached`, CR 613.8a).
pub(crate) fn reads_source_any(e: &CeEntry, p: &Part, pf: Option<&ProgFilter>) -> bool {
    reads_source_controller(e, p, pf) != SourceRead::No
}

/// Whether control entry `e` filters its members by candidate controller
/// rather than holding a locked or single-object scope (CR 613.8a).
pub(crate) fn filters_by_controller(e: &CeEntry, p: &Part, pf: Option<&ProgFilter>) -> bool {
    e.scope == ce_scope::NONE && (p.filter.ctl != Rel::Any || pf_reads_cand_ctl(pf))
}

/// Returns a copy of `e` with both its controller nibble and signature `CTL`
/// byte updated to `seat` (matching `chars::apply` for `Op::Control`).
fn with_controller(mut e: ChEntry, seat: u8) -> ChEntry {
    e.set_controller(seat);
    let mut s = sig_of(&e);
    set_field(&mut s, sig::CTL, 8, u64::from(seat_bit(usize::from(seat))));
    e.signature = s.to_le_bytes();
    e
}

/// Whether applying control entry `y` (giving `seat`) changes which
/// battlefield permanents controller-filtered control entry `x` applies to
/// (CR 613.8a "what it applies to").
fn changes_membership(
    w: &Walk<'_, '_>,
    y: (&CeEntry, &Part),
    x: (&CeEntry, &Part, Option<&ProgFilter>),
    seat: u8,
) -> bool {
    let you_x = effect_controller(w.f, w.walk, x.0);
    let you_y = effect_controller(w.f, w.walk, y.0);
    let bf = zone::battlefield(w.f.n);
    let r_set = w.sets.get(..w.words).unwrap_or(&[]);
    let y_fixed = derive::has(w.started, y.0.effect as usize)
        .then(|| w.fixed_set(y.0.effect))
        .flatten()
        .and_then(|k| w.sets.get(k * w.stride..k * w.stride + w.words));
    let pf_y = (w.pfs && y.0.record == NO_RECORD)
        .then(|| w.prog.part_filter(y.0.routine, y.0.part))
        .flatten();
    for (o, s) in w.f.slots.iter().take(w.f.slot_high).enumerate() {
        if s.zone != bf || s.status & status::PHASED_OUT != 0 || !derive::has(r_set, o) {
            continue;
        }
        let Some(&before) = w.walk.get(o) else {
            continue;
        };
        if before.controller() == seat {
            continue;
        }
        let y_hits = match y_fixed {
            Some(set) => derive::has(set, o),
            None => w.scope_ok(y.0, y.1, pf_y, you_y, &before, o),
        };
        if !y_hits {
            continue;
        }
        let was = w.scope_ok(x.0, x.1, x.2, you_x, &before, o);
        let after = with_controller(before, seat);
        let now = w.scope_ok(x.0, x.1, x.2, you_x, &after, o);
        if was != now {
            return true;
        }
    }
    false
}

/// Whether control entry `y` is a provider of control entry `x` (CR 613.8a):
/// either `x` reads its source's controller and `y` changes that source's
/// controller (Case A), `x` filters by candidate controller and `y` changes
/// whether some permanent passes `x`'s scope (Case B), or `x` is gated by a
/// `CONTROLS_AT_LEAST` condition whose count `y` moves (Case C).
pub(super) fn provides(w: &Walk<'_, '_>, y: &Entry, x: &Entry) -> Result<bool, DeriveError> {
    let (Some(py), Some(px)) = (y.part, x.part) else {
        return Ok(false);
    };
    if y.ce.effect == x.ce.effect || py.op != Op::Control || px.op != Op::Control || !w.live(&y.ce)
    {
        return Ok(false);
    }
    let seat = match (py.arg, py.from_regs) {
        (_, true) => match w.f.ce.get(y.ce.record as usize) {
            Some(r) if y.ce.record != NO_RECORD => r.regs.first().map_or(0, |&v| v as u8),
            _ => return Ok(false),
        },
        (Part::EFFECT_CONTROLLER, _) => effect_controller(w.f, w.walk, &y.ce),
        (a, _) => a as u8,
    };
    // CR 800.4a: a control effect for a departed seat changes nothing.
    if w.f.left & seat_bit(usize::from(seat)) != 0 {
        return Ok(false);
    }
    let pf_x = (w.pfs && x.ce.record == NO_RECORD)
        .then(|| w.prog.part_filter(x.ce.routine, x.ce.part))
        .flatten();
    // Case A: source-controller dependency (changes `x`'s "you", existence, or output).
    let read = reads_source_controller(&x.ce, &px, pf_x);
    if read != SourceRead::No {
        let src = x.ce.src as u16 as usize;
        // CR 613.8a: a blessing-only read changes nothing when the blessing
        // status under the new controller equals the current one.
        let differs = |cur: u8| {
            read == SourceRead::Controller
                || crate::ce::seat_blessed(w.f, cur) != crate::ce::seat_blessed(w.f, seat)
        };
        if w.walk
            .get(src)
            .is_some_and(|e| e.controller() != seat && differs(e.controller()))
            && reaches(w, &y.ce, &py, src)
        {
            return Ok(true);
        }
    }
    // Case C: a gated control entry's existence depends on a control change
    // that moves its condition's count (CR 613.8a, 611.3a). The condition
    // counts the permanents `x`'s controller controls, which are final once
    // every layer-2 control effect has applied, so the trial "as if `y`
    // applied" decides it here.
    if w.present(&x.ce)
        && !derive::has(w.started, x.ce.effect as usize)
        && x.ce.reserve as u8 == static_cond::CONTROLS_AT_LEAST
    {
        let mut copies = [trial::Copy::ZERO; MAX];
        // The single-effect form of `trial::applies_group`; past `MAX`
        // members, window by window (#1994).
        let holds = match trial::applies(w, y, &mut copies) {
            Ok(n) => w.cond_holds_over(&x.ce, copies.get(..n).unwrap_or(&[])),
            Err(DeriveError::Capacity(_)) => {
                let fill = |win, out: &mut [trial::Copy; MAX]| trial::applies_in(w, y, win, out);
                trial::holds_over_windowed(w, fill, &x.ce)?
            }
            Err(e) => return Err(e),
        };
        if w.cond_holds(&x.ce) != holds {
            return Ok(true);
        }
    }
    // Case B: membership-change dependency (changes what `x` applies to).
    let fixed = derive::has(w.started, x.ce.effect as usize) && w.fixed_set(x.ce.effect).is_some();
    if !fixed
        && w.live(&x.ce)
        && filters_by_controller(&x.ce, &px, pf_x)
        && changes_membership(w, (&y.ce, &py), (&x.ce, &px, pf_x), seat)
    {
        return Ok(true);
    }
    Ok(false)
}

/// Whether `e` would have slot `o` among its members if it applied now: its
/// fixed set once started, else its scope as the walk stands (the one-slot
/// form of `Walk::members`).
fn reaches(w: &Walk<'_, '_>, e: &CeEntry, p: &Part, o: usize) -> bool {
    let fixed = derive::has(w.started, e.effect as usize)
        .then(|| w.fixed_set(e.effect))
        .flatten();
    if let Some(set) = fixed.and_then(|k| w.sets.get(k * w.stride..k * w.stride + w.words)) {
        return derive::has(set, o);
    }
    let you = effect_controller(w.f, w.walk, e);
    let pf = (w.pfs && e.record == NO_RECORD)
        .then(|| w.prog.part_filter(e.routine, e.part))
        .flatten();
    w.scoped(e, p, pf, you, o)
}
