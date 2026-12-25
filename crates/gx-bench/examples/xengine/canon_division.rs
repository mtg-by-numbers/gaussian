//! The canonical `DIVISION` of a total divided among targets as a spell is
//! cast, a triggered ability is put on the stack or an ability is activated
//! (CR 601.2d, 602.2b, 603.3d), for `CanonSession`.
//!
//! The engine asks one share per target, in target order, each at least 1 and
//! the last the rest (`cast::announce::share_bounds`). The contract (`canon.rs`
//! "Arrange, division and unless") gives each target one point first and
//! poses only the points above that floor, one `ASSIGN` decision per point
//! over the targets in canonical ref order, so the picks' counts are the
//! shares. The first share ask of a cast poses every such point; the answer to
//! each share ask (this one and the later ones) is the floor plus that
//! target's count. The plan between the asks lives in `divide_plan`: the
//! stack object's `u32` as two `u16`, then the shares by entry index (CR 601.2d).
//!
//! A spell whose object word is a run word (a divided amount read at cast, one
//! never-chosen place and a run of picks) is planned from the targets run: its
//! picks are the entries from the run word's start, and the share of entry `e`
//! is the share of the run's entry `e`. Every other spell is planned from its
//! places, as before.

use gx_core::control::{Decision, DecisionKind, FrameKind, Outcome, StepError, Topic, cast};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, owner_flag, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::{EmitStore, stack_word};
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

/// Plan layout in `divide_plan`: the object's two halves, then a share per target.
const HEAD: usize = 2;
const MAX_TARGETS: usize = 8;
/// A share per entry of the targets run; the places are its first entries.
const MAX_ENTRIES: usize = stack_word::MAX_TARGETS;

impl<P: Program> CanonSession<'_, P> {
    /// Whether `d` is a share ask of a divided cast, triggered ability or
    /// activated ability (CR 601.2d, 602.2b, 603.3d).
    pub(super) fn is_divide_ask(&mut self, d: &Decision) -> bool {
        d.kind == DecisionKind::Choose
            && d.topic == Topic::Announce
            && cast::divide_at(self.g, d.frame).is_some()
    }

    /// Answers one share ask of a divided cast from the `DIVISION` sequence.
    pub(super) fn handle_divide(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let purpose = self.purpose_at(d.frame);
        let Some(idx) = self.divide_answer(&d, &buf[..n], purpose) else {
            if !self.stopped {
                self.stop_with(
                    ExceptionClass::Unencodable,
                    "divided cast share not planned",
                );
            }
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, idx)
    }

    /// The native index of the share the plan gives the target the engine asks
    /// about, planning (and posing the points) first when the cast's first
    /// share is being asked.
    fn divide_answer(&mut self, d: &Decision, codes: &[u32], purpose: u64) -> Option<u16> {
        let (o, cursor) = cast::divide_at(self.g, d.frame)?;
        let is_cast = {
            let r = EmitStore::regions(self.g);
            gx_core::control::frame_at(r.frames, r.control.used, d.frame)
                .is_some_and(|f| f.kind == FrameKind::Cast)
        };
        let mut count = MAX_TARGETS;
        let mut run_start = None;
        if is_cast {
            let (card, face) = {
                let r = EmitStore::regions(self.g);
                let sl = r.slots.get(usize::from(o.slot))?;
                (sl.card, sl.face)
            };
            let Some((n, modes, routine)) = self
                .book
                .spell(card, face)
                .map(|s| (s.targets.len().min(MAX_TARGETS), s.modes, s.routine))
            else {
                self.stop_with(ExceptionClass::Unencodable, "divided cast without a spell");
                return None;
            };
            if modes != 0 {
                self.stop_with(ExceptionClass::Unencodable, "modal divided cast");
                return None;
            }
            count = n;
            run_start = usize::from(self.book.run_word(routine)).checked_sub(1);
        }
        // A trigger's or activation's targets beyond its own run read `UNCHOSEN`.
        let (targets, run_n) = cast::targets_run(self.g, o);
        // CR 601.2c: an "up to" target that was not chosen takes no share.
        let live = live_entries(&targets, run_n, count, run_start);
        let first = *live.first()?;
        let key = o.to_u32();
        let fresh = cast::share_of(self.g, o, first) == 0
            || self.divide_plan.len() != HEAD + MAX_ENTRIES
            || (u32::from(self.divide_plan[0]) | u32::from(self.divide_plan[1]) << 16) != key;
        if fresh {
            // The first share leaves 1 for each later target, so the largest
            // one offered says what the engine divides, also when the spell
            // reads its amount (`DIVIDE_READ`).
            let most = codes.iter().filter_map(|&c| match decode(c) {
                Action::Choose { n } => u16::try_from(n).ok(),
                _ => None,
            });
            let total = most.max()? + (live.len() - 1) as u16;
            self.plan_division(d, (key, total), &live, &targets, purpose)?;
        }
        let share = *self.divide_plan.get(HEAD + cursor)?;
        let found = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if n == u32::from(share)));
        if found.is_none() {
            self.stop_with(ExceptionClass::Unencodable, "planned share is not offered");
        }
        found.map(|i| i as u16)
    }

    /// Poses the points above the one-each floor (CR 601.2d) and stores the
    /// resulting shares.
    fn plan_division(
        &mut self,
        d: &Decision,
        (key, total): (u32, u16),
        live: &[usize],
        targets: &[u32; MAX_ENTRIES],
        purpose: u64,
    ) -> Option<()> {
        let Some(extra) = usize::from(total).checked_sub(live.len()) else {
            self.stop_with(
                ExceptionClass::Unencodable,
                "divided total below its targets",
            );
            return None;
        };
        let mut cands: Vec<Cand> = Vec::with_capacity(live.len());
        for &i in live {
            let t = targets[i];
            let code = if (t as usize) < self.seats {
                pack(act::ASSIGN, 0, seat_ref(t as u8), 0, 0)
            } else {
                let Some((r, owner)) = self
                    .refs
                    .ref_and_owner_of_objref(self.g, ObjRef::from_u32(t))
                else {
                    self.stop_with(ExceptionClass::Unencodable, "divided target has no ref");
                    return None;
                };
                pack(act::ASSIGN, 0, r, 0, owner_flag(owner))
            };
            cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: 0,
            });
        }
        let shares = spread(live, extra, |_| {
            self.cands.clear();
            self.cands.extend_from_slice(&cands);
            let ch = self.pose_canon(d.answerer, kind::DIVISION, purpose)?;
            Some(usize::from(ch.native_idx))
        })?;
        self.divide_plan.clear();
        self.divide_plan.push(key as u16);
        self.divide_plan.push((key >> 16) as u16);
        self.divide_plan.extend_from_slice(&shares);
        Some(())
    }
}

/// The entries of the targets run `targets` (`n` long) that take a share: for a
/// spell dividing over a run word starting at entry `run_start`, its chosen
/// picks; else the chosen places among the first `places`.
fn live_entries(
    targets: &[u32; MAX_ENTRIES],
    n: usize,
    places: usize,
    run_start: Option<usize>,
) -> Vec<usize> {
    let (from, to) = match run_start {
        Some(start) => (start, n),
        None => (0, places),
    };
    (from..to.min(MAX_ENTRIES))
        .filter(|&i| targets[i] != stack_word::UNCHOSEN)
        .collect()
}

/// The shares of `live` entries: one each, then `extra` points each given to
/// the entry `pick` names (`None` stops the plan).
fn spread(
    live: &[usize],
    extra: usize,
    mut pick: impl FnMut(usize) -> Option<usize>,
) -> Option<[u16; MAX_ENTRIES]> {
    let mut shares = [0u16; MAX_ENTRIES];
    for &i in live {
        shares[i] = 1;
    }
    for k in 0..extra {
        shares[pick(k)?] += 1;
    }
    Some(shares)
}

#[cfg(test)]
#[path = "canon_division_tests.rs"]
mod tests;
