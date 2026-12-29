//! Printed alternative costs folded into priority `CAST` options for
//! `CanonSession` (CR 118.9, 601.2b, 702.74a, 702.109a, 702.137a, 702.152a,
//! 702.185a).
//!
//! `gx-core` lists one `Action::Cast` per castable face and poses `alt_ask`
//! (`Choose(0)` printed vs `Choose(1)` alternative) at `Topic::Announce` when
//! both costs are payable (eliding it when only one is). The canonical
//! contract (`gx_oracle::canon::CAST`) puts the alternative-cost ordinal in
//! `x` (`0` for the printed cost, `1` for the face's printed alternative cost,
//! or `(1 << 4) | face` for a non-front face) and poses one `CAST` per payable
//! way.
//!
//! This module fork-probes each eligible `Action::Cast` using `canon_kick`'s
//! reusable `Probe` buffer to classify it as printed-only, alternative-only,
//! or both, rewrites or duplicates the candidate accordingly, and answers
//! `alt_ask` silently in `handle_choose` from the chosen priority option.

use std::mem::offset_of;

use gx_bench::transition::n4::St;
use gx_core::control::{Decision, Env, FrameKind, Outcome, Topic, apply, cast, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, pack, unpack};
use gx_prog::casting::rider;
use gx_state::event::EmitStore;
use gx_state::facts;
use gx_state::journal::Full;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession, kick};
use crate::canon_chance::ChanceLog;
use crate::canon_state::CountingRng;

/// `gx_state::event::emit::cast_as::FACE_DOWN` (CR 702.37c) and private
/// `gx_core::control::cast::origin` cast-as modes / `exec::zone_code::HAND`.
const FACE_DOWN: u8 = 6;
const FLASHBACK: u8 = 8;
const EXILE_PERMIT: u8 = 12;
const FREE_HAND: u8 = 14;
const MADNESS: u8 = 16;
const FORETELL_CAST_AS: u8 = 18;
const ZONE_HAND: u8 = 1;

/// State of the printed alternative-cost priority fold.
#[derive(Default)]
pub(super) struct AltState {
    both_printed: Vec<u64>,
    both_alt: Vec<u64>,
    /// Pending `alt_ask` answer from the chosen priority cast (`Some(true)` =
    /// alternative `Choose(1)`, `Some(false)` = printed `Choose(0)`).
    answer: Option<bool>,
}

impl AltState {
    pub(super) fn clear(&mut self) {
        self.both_printed.clear();
        self.both_alt.clear();
        self.answer = None;
    }

    pub(super) fn select(&mut self, ch_code: u64) {
        self.answer = if self.both_alt.contains(&ch_code) {
            Some(true)
        } else if self.both_printed.contains(&ch_code) {
            Some(false)
        } else {
            None
        };
    }
}

enum AltProbe {
    PrintedOnly,
    AltOnly,
    Both,
}

const fn alt_x(face: u8) -> u16 {
    if face == 0 {
        1
    } else {
        (1 << 4) | (face as u16)
    }
}

fn with_x(code: u64, x: u16) -> u64 {
    let u = unpack(code);
    pack(u.act, u.a, u.b, x, u.flags)
}

/// If `d` and `codes` match the cast announce alternative-cost question
/// (CR 601.2b, 118.9), returns `Some((idx0, idx1, conditional))` with the
/// listing positions of `Choose(0)` (printed) and `Choose(1)` (alternative),
/// and whether the face's alternative-cost record has a condition beside it.
fn alt_ask_shape<P: Program>(
    g: &mut St,
    book: &P,
    d: &Decision,
    codes: &[u32],
) -> Option<(u16, u16, bool)> {
    if d.topic != Topic::Announce || !book.has_casting() || codes.len() != 2 {
        return None;
    }
    let r = EmitStore::regions(g);
    let f = frame_at(r.frames, r.control.used, d.frame)?;
    if f.kind != FrameKind::Cast || f.pc != cast::stage::ANNOUNCE {
        return None;
    }
    let at = usize::from(f.at);
    let part = *r.frames.get(at + offset_of!(CastFrame, part))?;
    let flags = *r.frames.get(at + offset_of!(CastFrame, flags))?;
    if part != 0 || flags & (cast::flag::FREE | cast::flag::ALT_ASKED) != 0 {
        return None;
    }
    let off = at + offset_of!(CastFrame, obj);
    let ob = r.frames.get(off..off + 4)?;
    let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
    let sl = r.slots.get(usize::from(o.slot))?;
    if matches!(
        sl.cast_as,
        FACE_DOWN | FLASHBACK | MADNESS | FORETELL_CAST_AS
    ) {
        return None;
    }
    let rec = book
        .casting(sl.card, sl.face)
        .iter()
        .position(|c| c.alternative())?;
    if book.has_alt_riders() && book.alt_rider(sl.card, sl.face) == rider::WARP {
        let from = *r.frames.get(at + offset_of!(CastFrame, from))?;
        if from != ZONE_HAND {
            return None;
        }
    }
    let (mut idx0, mut idx1) = (None, None);
    for (i, &c) in codes.iter().enumerate() {
        match decode(c) {
            Action::Choose { n: 0 } => idx0 = Some(i as u16),
            Action::Choose { n: 1 } => idx1 = Some(i as u16),
            _ => return None,
        }
    }
    let beside = book.cast_extra(sl.card, sl.face, u8::try_from(rec).ok()?);
    Some((idx0?, idx1?, beside.is_some_and(|x| x.number.is_some())))
}

/// Whether the probe store took the alternative cost for casting `slot`:
/// either a live `CastFrame` for `slot` has `cast::flag::ALT`, or the spell
/// already committed to the stack with `facts::ALT != 0`.
fn probe_used_alt(g: &mut St, slot: u16) -> bool {
    let r = EmitStore::regions(g);
    let mut cur = r.control.top;
    for _ in 0..16 {
        let Some(f) = frame_at(r.frames, r.control.used, cur) else {
            break;
        };
        let at = usize::from(f.at);
        if f.kind == FrameKind::Cast
            && let Some(ob) = r
                .frames
                .get(at + offset_of!(CastFrame, obj)..at + offset_of!(CastFrame, obj) + 4)
        {
            let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
            let fl = r
                .frames
                .get(at + offset_of!(CastFrame, flags))
                .copied()
                .unwrap_or(0);
            if o.slot == slot && fl & cast::flag::ALT != 0 {
                return true;
            }
        }
        if f.below >= cur || f.below == u16::MAX {
            break;
        }
        cur = f.below;
    }
    let stack = zone::stack(r.n);
    r.slots
        .get(usize::from(slot))
        .is_some_and(|s| s.zone == stack)
        && r.facts
            .get(usize::from(slot))
            .is_some_and(|&w| facts::get(w, facts::ALT) != 0)
}

impl<P: Program> CanonSession<'_, P> {
    /// Folds printed alternative costs into the priority candidates in
    /// `self.cands`: rewrites `x` in place when only the alternative cost is
    /// payable, and appends an `alt_x` twin when both costs are payable.
    pub(super) fn fold_alt_casts(&mut self, d: &Decision) {
        self.alt.clear();
        if !self.book.has_casting() {
            return;
        }
        for i in 0..self.cands.len() {
            let c = self.cands[i];
            if unpack(c.code).act != act::CAST {
                continue;
            }
            let Action::Cast { slot, face, mode } = decode(c.native_code) else {
                continue;
            };
            if matches!(
                mode,
                FACE_DOWN | FLASHBACK | FREE_HAND | MADNESS | FORETELL_CAST_AS
            ) || (mode == EXILE_PERMIT && face != 0)
            {
                continue;
            }
            let card = EmitStore::regions(self.g)
                .slots
                .get(usize::from(slot))
                .map_or(0, |s| s.card);
            if !self
                .book
                .casting(card, face)
                .iter()
                .any(|r| r.alternative())
            {
                continue;
            }
            let alt_code = with_x(c.code, alt_x(face));
            match self.probe_alt(d, c.native_idx, slot) {
                AltProbe::PrintedOnly => {}
                AltProbe::AltOnly => self.cands[i].code = alt_code,
                AltProbe::Both if alt_code != c.code => {
                    self.cands.push(Cand {
                        code: alt_code,
                        ..c
                    });
                    self.alt.both_printed.push(c.code);
                    self.alt.both_alt.push(alt_code);
                }
                AltProbe::Both => {}
            }
        }
    }

    fn probe_alt(&mut self, d: &Decision, idx: u16, slot: u16) -> AltProbe {
        self.probe_apply(d, idx, |p, book, rng, out| {
            if let Ok(Outcome::Decision(d2)) = out {
                let mut buf = [0u32; 1024];
                let n = kick::probe_codes(p, book, rng, &d2, &mut buf);
                if let Some((_idx0, idx1, conditional)) =
                    alt_ask_shape(&mut p.g, book, &d2, &buf[..n])
                {
                    if !conditional {
                        return AltProbe::Both;
                    }
                    let mut log = ChanceLog::default();
                    let mut env = Env::new(rng, book, &mut *p.x);
                    let _ = apply::<Full, ChanceLog, St, CountingRng>(
                        &mut p.g, &mut p.d, &mut log, &mut env, d2.tag, idx1,
                    );
                    return if probe_used_alt(&mut p.g, slot) {
                        AltProbe::Both
                    } else {
                        AltProbe::PrintedOnly
                    };
                }
            }
            if probe_used_alt(&mut p.g, slot) {
                AltProbe::AltOnly
            } else {
                AltProbe::PrintedOnly
            }
        })
    }

    /// Silent answer to `alt_ask` (CR 601.2b, 118.9) from the priority `CAST`
    /// option already chosen: `Choose(1)` for the alternative cost, `Choose(0)`
    /// for the printed cost. `None` for any other decision.
    pub(super) fn alt_answer(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        let (idx0, idx1, conditional) = alt_ask_shape(self.g, self.book, d, codes)?;
        if let Some(want_alt) = self.alt.answer.take() {
            return Some(if want_alt { idx1 } else { idx0 });
        }
        (!conditional).then_some(idx0)
    }
}

#[cfg(test)]
#[path = "canon_alt_tests.rs"]
mod tests;
