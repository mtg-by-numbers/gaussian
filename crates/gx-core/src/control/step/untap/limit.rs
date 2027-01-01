//! `gx-core::control::step::untap::limit`: "can't untap more than N [permanents] during their untap step"
//! (CR 502.3, 101.2), a player rule of the kind [`UNTAP_LIMIT`](kind::UNTAP_LIMIT).
//!
//! The active player chooses which untap (CR 502.3), in the one pick list the step asks ([`super::ask`]).
//! With no limit in the way that list is of what stays tapped. When more would untap than a limit lets, it is of
//! what does untap: the permanents under such a limit, and those that may stay tapped. A permanent is
//! offered while every limit it is under has room for it ([`open`]), so the picks keep to all of them at once;
//! the list ends when nothing is offered, or as the player likes once all that is offered may stay tapped. What
//! no limit holds back untaps unasked.
//!
//! The limits are read anew at each prompt: one whose source has left with its player holds no more
//! (CR 800.4a).
//!
//! Cost: two flag tests in a program without such a rule; else one walk of the permanents for each untap step
//! and for each question about its list.

use core::mem::offset_of;

use gx_prog::filter::{self, FilterCx, patch};
use gx_prog::player_rule::{PlayerRule, gate, kind};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use crate::control::activate::SLOT_WORDS;
use crate::control::combat::{SlotSet, members};
use crate::control::{Ctx, FrameKind, GameStore, StepError, choose, player_rules};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The `reg` of a pick list of what untaps; 0 is one of what stays tapped.
pub(super) const UNTAPS: u8 = 1;

/// The most different limits one untap step keeps to; with more the game stops by name.
const MOST: usize = 8;

/// The limits on the active seat now, each with the controller of its source.
pub(in crate::control) struct Limits {
    rows: [(PlayerRule, u8); MOST],
    n: usize,
}

impl Limits {
    /// No limit.
    pub(super) const NONE: Self = Self {
        rows: [(PlayerRule::NONE, 0); MOST],
        n: 0,
    };

    /// Adds `row`, or the tighter of it and the one on the same permanents; false when there is no place.
    fn add(&mut self, row: (PlayerRule, u8)) -> bool {
        let n = self.n;
        if let Some(x) = self.rows.iter_mut().take(n).find(|x| same(x, &row)) {
            if gate::plain(row.0.n) < gate::plain(x.0.n) {
                *x = row;
            }
            return true;
        }
        let Some(x) = self.rows.get_mut(n) else {
            return false;
        };
        *x = row;
        self.n += 1;
        true
    }

    /// The limits, with the bit each has in [`Limits::over`].
    fn each(&self) -> impl Iterator<Item = (u8, &(PlayerRule, u8))> {
        self.rows
            .iter()
            .take(self.n)
            .enumerate()
            .map(|(k, r)| (1 << k, r))
    }

    /// Whether there is none.
    pub(super) const fn none(&self) -> bool {
        self.n == 0
    }

    /// The limits the permanent in slot `si` is under, a bit for each.
    pub(super) fn over<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        si: usize,
    ) -> u8 {
        let (v, prog) = (cx.d.view(), cx.env.derive.prog);
        let Some((e, slot)) = chars::get(&v, si).zip(cx.g.regions().slots.get(si)) else {
            return 0;
        };
        let obj = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        };
        let mut out = 0;
        for (bit, (r, you)) in self.each() {
            let c = chars::candidate(prog, &e, obj.to_u32(), &r.filter, Some(slot));
            let fx = FilterCx {
                controller: *you,
                ..FilterCx::default()
            };
            // Engine point (CR 502.3): wrong, a limit is on all permanents, whatever it names.
            if filter::test(&r.filter, &c, &fx) || gx_state::mutant::on("untap-limit-on-anything") {
                out |= bit;
            }
        }
        out
    }

    /// The limits the permanents `of` break when `spare` is 0, or leave no room for one more when it is 1.
    pub(super) fn full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        of: &SlotSet,
        spare: u32,
    ) -> u8 {
        let mut count = [0u32; MOST];
        for si in members(of, 0) {
            let over = self.over(cx, si);
            for (k, c) in count.iter_mut().enumerate() {
                *c += u32::from(over >> k & 1);
            }
        }
        let mut out = 0;
        for ((bit, (r, _)), c) in self.each().zip(count) {
            let most = u32::from(gate::plain(r.n));
            if c + spare > most {
                out |= bit;
            }
        }
        out
    }
}

/// Whether two limits, each with the controller of its source, are on the same permanents.
fn same(a: &(PlayerRule, u8), b: &(PlayerRule, u8)) -> bool {
    let f = &a.0.filter;
    let clauses = f.clauses.iter().take(usize::from(f.n));
    let whose = f.ctx_reads != 0 || clauses.into_iter().any(|c| c.patch != patch::NONE);
    *f == b.0.filter && (a.1 == b.1 || !whose)
}

/// The limits on `seat` in its untap step now: of those on the same permanents only the tightest, which the others
/// follow from. `chars` is up to date when there is one.
#[cold]
#[inline(never)]
pub(super) fn gather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Limits, StepError> {
    let mut out = Limits::NONE;
    cx.pull(ViewId::Chars)?;
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let limit = |k| k == kind::UNTAP_LIMIT;
    let mut all = true;
    player_rules::each_from(prog, cx.g, &v, seat, limit, |r, at| {
        let you = chars::controller_at(&v, usize::from(at.slot)).unwrap_or(seat);
        all &= out.add((*r, you));
    });
    if !all {
        return Err(StepError::Stall(CapacityExceeded {
            what: Capacity::Pool,
            need: MOST as u32 + 1,
            free: MOST as u32,
        }));
    }
    Ok(out)
}

/// Whether a limit can be there at all: two flag tests, before [`gather`].
#[inline]
pub(super) fn may_be(prog: &dyn Program) -> bool {
    // Engine point (CR 502.3): wrong, no limit is read.
    player_rules::may_limit_untaps(prog) && !gx_state::mutant::on("untap-limit-unread")
}

/// Whether the `Choose` frame at `at` is the untap step's list of what untaps, which keeps to the limits.
#[inline]
pub(in crate::control) fn is_list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    if !may_be(cx.env.derive.prog)
        || cx.read(at + offset_of!(FrameChoose, ckind), 1) as u8 != choose::kind::OBJECT
        || !untaps(cx, at)
    {
        return false;
    }
    let dest = cx.read(at + offset_of!(FrameChoose, dest), 2) as u16;
    cx.frame(dest).is_some_and(|f| f.kind == FrameKind::Step)
}

/// The limits the list at `at` keeps to now.
fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<Limits, StepError> {
    let seat = cx.read(at + offset_of!(FrameChoose, seat), 1) as u8;
    gather(cx, seat)
}

/// Whether the list at `at` offers a pick.
#[cold]
#[inline(never)]
pub(in crate::control) fn left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<bool, StepError> {
    let l = of(cx, at)?;
    Ok(open(cx, at, &l).iter().any(|&w| w != 0))
}

/// Whether the untap step's list at `at` is of what untaps.
pub(super) fn untaps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    cx.read(at + offset_of!(FrameChoose, reg), 1) as u8 == UNTAPS
}

/// What the list at `at` offers next: every marked permanent that is
/// not picked and under no full limit.
fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    l: &Limits,
) -> SlotSet {
    let seat = cx.read(at + offset_of!(FrameChoose, seat), 1) as u8;
    let (mut set, mut picked): (SlotSet, SlotSet) = ([0; SLOT_WORDS], [0; SLOT_WORDS]);
    let v = cx.d.view();
    for i in 0..cx.g.regions().slots.len() {
        if !choose::object::member(cx.g, &v, at, seat, i) {
            continue;
        }
        let to = match choose::picked_slot(cx.g, at, i) {
            true => &mut picked,
            false => &mut set,
        };
        if let Some(w) = to.get_mut(i / 32) {
            *w |= 1 << (i % 32);
        }
    }
    let full = l.full(cx, &picked, 1);
    let all = set;
    for si in members(&all, 0) {
        if l.over(cx, si) & full != 0
            && let Some(w) = set.get_mut(si / 32)
        {
            *w &= !(1 << (si % 32));
        }
    }
    set
}

/// Whether the player owes a pick among `open`: one of them has to untap if it can (CR 502.3), for only those
/// that may stay tapped do as the player likes.
fn owes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    open: &SlotSet,
) -> Result<bool, StepError> {
    let seat = cx.read(at + offset_of!(FrameChoose, seat), 1) as u8;
    let mut left = *open;
    player_rules::keep_tapped(cx, seat, |slot| {
        if let Some(w) = left.get_mut(usize::from(slot) / 32) {
            *w &= !(1 << (slot % 32));
        }
    })?;
    Ok(left.iter().any(|&w| w != 0))
}

/// The list's decisions in canonical order: each permanent [`open`], then `DONE` when none is owed.
#[cold]
#[inline(never)]
pub(in crate::control) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let l = &of(cx, at)?;
    let set = open(cx, at, l);
    for si in members(&set, 0) {
        if !sink.push(code(class::CHOOSE, si as u32 + OBJECT_BASE)) {
            return Ok(());
        }
    }
    if !owes(cx, at, &set)? {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

/// Answers the list's decision: `DONE`, or a permanent that is [`open`].
#[cold]
#[inline(never)]
pub(in crate::control) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    action: u32,
) -> Result<(), StepError> {
    let l = &of(cx, at)?;
    let set = open(cx, at, l);
    let count = at + offset_of!(FrameChoose, picked);
    if class_of(action) == class::DONE {
        if owes(cx, at, &set)? {
            return Err(StepError::OutOfRange);
        }
        let max = cx.read(at + offset_of!(FrameChoose, max), 1);
        return cx.set(count, 1, max);
    }
    let si = arg_of(action)
        .checked_sub(OBJECT_BASE)
        .filter(|_| class_of(action) == class::CHOOSE)
        .ok_or(StepError::OutOfRange)? as usize;
    if set.get(si / 32).is_none_or(|w| w & (1 << (si % 32)) == 0) {
        return Err(StepError::OutOfRange);
    }
    let bit = at + choose::SET + si / 8;
    let b = cx.read(bit, 1);
    cx.set(bit, 1, b | 1 << (si % 8))?;
    let picked = cx.read(count, 1).saturating_add(1);
    cx.set(count, 1, picked)?;
    // `choose::bounds` reports `min - picked`: one more while one is owed.
    let left = open(cx, at, l);
    let min = match owes(cx, at, &left)? {
        true => picked.saturating_add(1).min(255),
        false => 0,
    };
    cx.set(at + offset_of!(FrameChoose, min), 1, min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_prog::filter::{Clause, Filter};

    /// A limit of `n` on what has the type bit `k`, of the source controller's permanents when `own`.
    fn row(k: u32, n: u8, own: bool, you: u8) -> (PlayerRule, u8) {
        let mut filter = Filter::ANY;
        filter.n = 1;
        filter.clauses[0] = Clause {
            mask: 1 << k,
            want: 1 << k,
            patch: if own { patch::CTRL_EQ } else { patch::NONE },
        };
        let r = PlayerRule {
            kind: kind::UNTAP_LIMIT,
            n,
            filter,
        };
        (r, you)
    }

    /// CR 502.3: of limits on the same permanents the tightest says it all, whoever controls their sources.
    #[test]
    fn limits_on_the_same_permanents_are_one() {
        let mut l = Limits::NONE;
        for (n, you) in [(2, 0), (1, 1), (3, 2)] {
            assert!(l.add(row(0, n, false, you)));
        }
        assert_eq!((l.n, l.rows[0].0.n), (1, 1));
        // One that names its controller's permanents is another for each controller.
        assert!(l.add(row(0, 1, true, 0)) && l.add(row(0, 1, true, 1)));
        assert_eq!(l.n, 3);
    }

    /// A limit without a place is not dropped: `gather` stops by name.
    #[test]
    fn a_ninth_different_limit_has_no_place() {
        let mut l = Limits::NONE;
        assert!((0..MOST as u32).all(|k| l.add(row(k, 1, false, 0))));
        assert!(!l.add(row(MOST as u32, 1, false, 0)));
        assert!(l.add(row(3, 0, false, 0)));
    }
}
