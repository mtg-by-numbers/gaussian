//! `gx-core::control::activate::bar`: the sources a payment window must not
//! offer for an `Activate` frame (CR 601.2h, 602.2b, 602.5a).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::costs::Outer;
use super::potential::{life_cost, own_spend};
use super::question::after;
use super::{SLOT_WORDS, ability_of, costs};
use crate::mana::{self, Supply};
use core::mem::offset_of;
use gx_prog::op::Opcode;
use gx_prog::spell::{Ability, Pips};
use gx_state::event::mana::CELLS;

const OBJ: usize = offset_of!(CastFrame, obj);
const SEAT: usize = offset_of!(CastFrame, seat);

/// What a payment window must not offer for an `Activate` frame: its own
/// source when the ability has `{T}` (CR 601.2h, 602.5a), and a source whose
/// mana ability sacrifices or taps it while a chosen or tap cost leg needs it
/// as a candidate (CR 602.2b, 601.2h): once spent the leg is short and the
/// activation can only roll back.
#[derive(Clone, Copy)]
pub struct Bar {
    pub(super) reserved: Option<u16>,
    pub(super) outer_reserved: Option<Outer>,
    pub(super) lost: Option<Lost>,
    /// The life the frame's own cost still takes (CR 119.4, 601.2h), and what the
    /// payer has beyond it: a mana ability may take that much and no more.
    pub(super) owed: u32,
    spare: u32,
}

/// The sources an activation's cost legs need, as two slot sets back to back:
/// the first holds those whose mana ability taking them away as its cost
/// leaves a leg short, the second those whose `{T}` leaves a tap leg short
/// (CR 602.2b, 601.2h). A tapped source is still a candidate of a sacrifice or
/// discard leg, so the two differ.
pub(super) type Lost = [u32; 2 * SLOT_WORDS];

/// Which halves of a [`Lost`] set bar ability `ab` of the permanent in `slot`: the first bars a mana
/// ability after which its source is gone (a sacrifice, a move of it to hand or exile, CR 602.2b, 118.3,
/// or the last counter its cost takes, [`after::uses_up`]), the second one with `{T}`
/// (CR 601.2h). The one place that says which of a lost source's mana
/// abilities the set leaves out.
pub(super) fn lost_halves<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> [bool; 2] {
    [after::uses_up(cx, slot, ab), ab.tap]
}

/// Whether `slot` sits in half `half` of `lost`.
pub(super) fn lost_bit(lost: &Lost, half: usize, slot: u16) -> bool {
    lost.get(half * SLOT_WORDS + usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}

/// Whether `lost` bars ability `ab` of the permanent in `slot`: a source that
/// takes itself away as its cost and sits in the first set, or one with `{T}`
/// in the second.
pub(super) fn lost_bars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    lost: &Lost,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    let [sacs, taps] = lost_halves(cx, slot, ab);
    (sacs && lost_bit(lost, 0, slot)) || (taps && lost_bit(lost, 1, slot))
}

impl Bar {
    /// Nothing is barred.
    pub const NONE: Self = Self {
        reserved: None,
        outer_reserved: None,
        lost: None,
        owed: 0,
        spare: 0,
    };

    /// A bar of a play whose own `{T}` needs `slot`.
    #[cfg(test)]
    pub(in crate::control) const fn needing(slot: u16) -> Self {
        Self {
            reserved: Some(slot),
            ..Self::NONE
        }
    }

    /// A bar of a play whose own cost still takes `life`.
    #[cfg(test)]
    pub(in crate::control) const fn needing_life(life: u32) -> Self {
        Self {
            owed: life,
            ..Self::NONE
        }
    }

    /// Whether a walk under this bar is the seat's own: nothing barred, no life kept back.
    pub(super) const fn is_open(&self) -> bool {
        self.reserved.is_none()
            && self.outer_reserved.is_none()
            && self.lost.is_none()
            && self.owed == 0
    }

    /// Only the slot `reserved` is barred.
    pub const fn slot(reserved: Option<u16>) -> Self {
        Self {
            reserved,
            outer_reserved: match reserved {
                Some(slot) => Some(Outer::gone(slot)),
                None => None,
            },
            lost: None,
            owed: 0,
            spare: 0,
        }
    }

    /// `self` for a payment whose own cost still takes `life` from `seat` (CR 119.4,
    /// 601.2h). None is kept back while a source can still give life ([`gives_life`]).
    #[inline]
    pub(in crate::control) fn owing<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        life: u32,
    ) -> Result<Self, StepError> {
        if life != 0 && !gives_life(cx, seat)? {
            let has = (cx.g.regions().seats.get(usize::from(seat))).map_or(0, |s| s.life);
            self.owed = life;
            self.spare = u32::try_from(has).unwrap_or(0).saturating_sub(life);
        }
        Ok(self)
    }

    /// The permanents in `set` (one bit a slot) barred as a payment's spent
    /// sources: no mana ability gives one up, as its own source or as a
    /// chosen cost (the first half of a [`Lost`] set, CR 601.2g, 601.2h).
    pub(crate) fn spent(set: &[u32; SLOT_WORDS]) -> Self {
        let mut lost = [0u32; 2 * SLOT_WORDS];
        if let Some(first) = lost.get_mut(..SLOT_WORDS) {
            first.copy_from_slice(set);
        }
        Self {
            reserved: None,
            outer_reserved: None,
            lost: Some(lost),
            owed: 0,
            spare: 0,
        }
    }

    /// What a walk under this bar starts from: the life the frame's own cost takes and
    /// `life` more are spent (CR 119.4, 601.2h), and no energy.
    pub(super) const fn spends(&self, life: u32) -> (u32, u32) {
        (life.saturating_add(self.owed), 0)
    }

    /// This bar, and the permanents in `set` kept besides: no mana ability
    /// gives one up or taps it, as its own source or as a chosen cost (both
    /// halves of a [`Lost`] set; `convoke::kept`, CR 601.2g, 702.51a).
    pub(crate) fn keeping(mut self, set: &[u32; SLOT_WORDS]) -> Self {
        let lost = self.lost.get_or_insert([0; 2 * SLOT_WORDS]);
        for (i, w) in lost.iter_mut().enumerate() {
            *w |= set.get(i % SLOT_WORDS).copied().unwrap_or(0);
        }
        self
    }

    /// This bar with the permanents in `set` in place of those it keeps untapped
    /// for a tap leg: which candidates such a leg keeps is the caller's to try
    /// (`tap_cost`, CR 601.2g, 601.2h).
    pub(super) fn only_keeping(mut self, set: &[u32; SLOT_WORDS]) -> Self {
        if let Some(l) = self.lost.as_mut() {
            l.split_at_mut(SLOT_WORDS).1.fill(0);
        }
        self.keeping(set)
    }

    /// The potential of `seat` under this bar [`Self::keeping`] `set`, less the
    /// slot `skip` (`convoke::kept`; `try_potential_into_bar` otherwise).
    pub(crate) fn potential_keeping<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, skip): (u8, Option<u16>),
        set: &[u32; SLOT_WORDS],
        s: &mut crate::mana::Supply,
    ) -> Result<(), StepError> {
        let k = self.keeping(set);
        let how = ([skip, k.reserved], k.lost.as_ref(), k.outer_reserved);
        super::try_potential_into_without_life(cx, seat, how, self.spends(0), (s, None, None))
    }

    /// This bar, and the sources the payments around it still need: no mana ability gives one up as
    /// its own source or as a chosen cost, nor uses the `{T}` of one whose cost has it (CR 118.3,
    /// 601.2g, 602.2b). The walk over the candidates reads the same (`costs::pick`).
    fn inside(mut self, around: &costs::outer::Further) -> Self {
        for &(o, taps) in around.iter().flatten() {
            let (w, bit) = (usize::from(o.slot()) / 32, 1u32 << (o.slot() % 32));
            let lost = self.lost.get_or_insert([0; 2 * SLOT_WORDS]);
            let halves = [(w, true), (SLOT_WORDS + w, taps)];
            for (i, _) in halves.iter().filter(|h| h.1) {
                if let Some(w) = lost.get_mut(*i) {
                    *w |= bit;
                }
            }
        }
        self
    }

    /// Whether the frame's own cost still takes life (CR 119.4, 601.2h).
    pub(in crate::control) const fn owes(&self) -> bool {
        self.owed != 0
    }

    /// Whether a permanent is kept for a cost still to be paid.
    pub(in crate::control) const fn keeps(&self) -> bool {
        self.reserved.is_some() || self.outer_reserved.is_some() || self.lost.is_some()
    }

    /// The slot an activation with `{T}` keeps for its own cost.
    pub const fn reserved(&self) -> Option<u16> {
        self.reserved
    }

    /// The source an enclosing activation reserves from inner mana abilities'
    /// cost legs (`{T}` or a sacrifice/move of it as "this", as
    /// `costs::outer::reserved` for the pick, CR 118.3, 601.2g, 602.2b).
    pub const fn outer_reserved(&self) -> Option<Outer> {
        self.outer_reserved
    }

    /// The source this frame's own cost gives up, where it may be tapped for mana first.
    pub(in crate::control) fn given(&self) -> Option<u16> {
        self.outer_reserved.and_then(Outer::to_tap)
    }

    /// This bar where [`Self::given`] may not be tapped by another cost either.
    pub(super) fn source_kept(&self) -> Self {
        Self {
            outer_reserved: self.outer_reserved.map(Outer::untapped),
            ..*self
        }
    }

    /// [`Outer::refuses`] of the source this frame's own cost needs.
    pub(super) fn outer_keeps(&self, slot: u16, taps: bool) -> bool {
        self.outer_reserved
            .is_some_and(|o| o.refuses(slot.into(), taps))
    }

    /// Whether a mana ability paying for this frame may not tap the permanent in `slot`
    /// as its cost: the frame's own cost still has to tap it (CR 118.3, 601.2g, 602.2b),
    /// as its source or for a tap leg. A source it only gives up may be tapped first
    /// ([`Outer::refuses`], as the pick reads it, CR 601.2h).
    pub(super) fn holds_untapped(&self, slot: u16) -> bool {
        self.reserved == Some(slot)
            || self.outer_keeps(slot, true)
            || self.lost.as_ref().is_some_and(|l| lost_bit(l, 1, slot))
    }

    /// Whether ability `ab` of the permanent in `slot` is barred, by what it gives up
    /// or by the life it takes from the frame's own cost.
    pub(in crate::control) fn bars<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        slot: u16,
        ab: &Ability<'_>,
    ) -> bool {
        self.reserved == Some(slot)
            || self
                .lost
                .as_ref()
                .is_some_and(|l| lost_bars(cx, l, slot, ab))
            || (self.owed != 0 && life_cost(ab) > self.spare)
    }

    /// [`Self::bars`] for a plain ability (`plain::is_plain`): `{T}` and no
    /// cost leg, so [`lost_halves`] is `[false, true]`.
    pub(in crate::control) fn bars_plain(&self, slot: u16) -> bool {
        self.reserved == Some(slot) || self.lost.as_ref().is_some_and(|l| lost_bit(l, 1, slot))
    }

    /// Whether `slot` must not be given up as the chosen cost object of a mana
    /// ability paying for this frame: it is the frame's own `{T}` source, or a
    /// permanent its own cost needs on the battlefield (either half of `lost`,
    /// CR 118.3, 601.2g, 602.2b).
    pub(super) fn bars_victim(&self, slot: u16) -> bool {
        self.reserved == Some(slot)
            || self.outer_keeps(slot, false)
            || self
                .lost
                .as_ref()
                .is_some_and(|l| lost_bit(l, 0, slot) || lost_bit(l, 1, slot))
    }
}

/// The permanents tapped before a payment begins, for reasons other than its
/// cost: none is left out of a walk as a source or as something to sacrifice, unless the flag
/// says so (a wrong engine).
#[derive(Clone, Copy)]
struct TappedFirst<'a>(&'a [u32; SLOT_WORDS], bool);

impl TappedFirst<'_> {
    fn has(&self, slot: u16) -> bool {
        super::SkipSlots::skipped(self.0, slot)
    }
}

impl super::SkipSlots for TappedFirst<'_> {
    fn skipped(&self, slot: u16) -> bool {
        self.1 && self.has(slot)
    }
    fn tapped(&self, slot: u16) -> bool {
        self.has(slot)
    }
}

/// Whether `seat` can pay `need` once the permanents in `set` are tapped, as
/// chosen attackers are before their costs are paid (CR 508.1f, 508.1i): their
/// `{T}` abilities are out and no tap cost takes one, but an ability without
/// `{T}` still works and a cost can still sacrifice one (CR 605.3a, 701.21a).
///
/// The walk claims helpers in one order, so an ability of a permanent in `set`
/// that taps others can take what makes more mana elsewhere. No ability has to
/// be used (CR 605.3a): a second walk leaves the permanents of `set` out. `out`
/// leaves them out of both (wrong).
pub(in crate::control) fn pays_tapped<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (set, out): (&[u32; SLOT_WORDS], bool),
    (need, admit): (&Pips, u128),
) -> Result<bool, StepError> {
    let mut lost: Lost = [0; 2 * SLOT_WORDS];
    if let Some(taps) = lost.get_mut(SLOT_WORDS..) {
        taps.copy_from_slice(set);
    }
    let mut s = Supply::of([0; CELLS]);
    super::try_potential_into_without(cx, seat, (TappedFirst(set, out), Some(&lost)), &mut s)?;
    // Engine point (CR 508.1i, 605.3a): wrong, only the walk with the attackers in it.
    if mana::pays(&s, need, admit) || gx_state::mutant::on("declared-attacker-always-taps-others") {
        return Ok(mana::pays(&s, need, admit));
    }
    let mut s = Supply::of([0; CELLS]);
    super::try_potential_into_without(cx, seat, (*set, None), &mut s)?;
    Ok(mana::pays(&s, need, admit))
}

/// The [`Bar`] of the `Activate` frame `f`.
pub fn frame_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Bar {
    try_frame_bar(cx, f).unwrap_or(Bar::NONE)
}

/// Fallible [`frame_bar`]: propagates a `SbaCand` capacity stall (D5).
pub(crate) fn try_frame_bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Bar, StepError> {
    let Some(ab) = super::frame_ability(cx, f) else {
        return Ok(Bar::NONE);
    };
    let src = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32).slot;
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let owed = owed_life(cx, f, seat, &ab);
    let around = costs::outer::further(cx, Some(f), None);
    let bar = Bar {
        owed: 0,
        spare: 0,
        reserved: ab.tap.then_some(src),
        outer_reserved: Outer::of_frame(cx, f, (&ab, src)),
        lost: super::xcost::at_costs(cx, f, &ab, move |cx, ab| costs::lost(cx, seat, src, ab))?,
    };
    let mut bar = bar.inside(&around);
    // CR 601.2g, 601.2h, 702.51a: what the spell around this payment tapped to pay is given up no
    // more, as its own source either. Engine point: wrong, only the spell's own window knows.
    if let Some(set) = crate::control::cast::convoke::spent::slots(cx, f)
        && !gx_state::mutant::on("tap-paid-source-given-up-inside")
    {
        let lost = bar.lost.get_or_insert([0; 2 * SLOT_WORDS]);
        for (w, s) in lost.iter_mut().zip(&set) {
            *w |= s;
        }
    }
    bar.owing(cx, seat, owed)
}

/// The life that the activation in frame `f` still pays after its mana ([`owed_life`]).
pub(in crate::control) fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> u32 {
    let ab = super::frame_ability(cx, f);
    ab.map_or(0, |ab| owed_life(cx, f, seat, &ab))
}

/// The life the cost of `ab` in the `Activate` frame `f` takes: its life legs and its
/// symbols announced as life (CR 119.4, 107.4f, 602.2b). None is left to take past the
/// mana stage.
fn owed_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
) -> u32 {
    // Engine point (CR 119.4, 601.2h): wrong, a mana ability may take any life there is.
    if ab.costs.is_empty()
        || f.pc != super::stage::MANA
        || gx_state::mutant::on("window-life-not-kept")
    {
        return 0;
    }
    let symbols: u32 = if super::flex::any(ab) {
        (0..ab.costs.len())
            .map(|i| u32::from(super::flex::life_at(cx, f, ab, i)))
            .sum()
    } else {
        0
    };
    own_spend(cx.g, seat, ab).0.saturating_add(symbols)
}

/// Whether `seat` still has a mana ability that gives life: what a payment has for a
/// cost in life is then not known before that ability is used (CR 119.3, 119.4, 601.2g).
#[cold]
#[inline(never)]
pub(super) fn gives_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    // Engine point (CR 119.3): wrong, the life a source gives is not counted.
    if gx_state::mutant::on("window-given-life-unread") {
        return Ok(false);
    }
    let mut found = false;
    super::walk(cx, seat, true, true, |cx, slot, mut want| {
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            // What pays a source's own mana cost is not decided yet.
            if ab.mana
                && ab.effect.ops.iter().any(|o| o.is(Opcode::GainLife))
                && (ab.cost != [0; 8] || super::try_ready(cx, seat, slot, &ab, true)?)
            {
                found = true;
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    Ok(found)
}

/// Whether ability `i` of the permanent in `slot` is one `bar` leaves out.
pub fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bar: &Bar,
    slot: u16,
    i: u8,
) -> bool {
    let prog = cx.env.derive.prog;
    ability_of(cx.g, &*cx.d, prog, slot, i).is_some_and(|ab| bar.bars(cx, slot, &ab))
}
