//! `gx-core::control::activate::potential::met`: what a potential walk read
//! besides the seat's mana sources (CR 118.10, 601.2h).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::legs::{ASKERS, Budget};
use super::{Ctx, GameStore, StepError, Supply};
use crate::control::activate::SLOT_WORDS;
use crate::control::question::reach::Reach;

/// [`super::try_potential_into`], and into `met` what the walk met, with
/// whether some ready test read an activation condition ([`Met::cond`], from
/// `Env::cond_read`, which a walk nested in another leaves set for the outer).
/// Returns whether the supply is exact (no declared limit counted and at least
/// one empty pool cell), serving from `derived.mana_potential`'s per-seat
/// `SeatSupply` cache when fresh (05 D-IL2).
pub(crate) fn try_potential_met<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    s: &mut Supply,
    met: &mut Met,
    memo: Option<&mut super::super::plain::Memo>,
) -> Result<bool, StepError> {
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let key = super::cache::key_of(cx, seat);
    if let Some(k) = key
        && let Some(exact) = super::cache::try_load_supply(cx, seat, k, s, Some(met))
    {
        met.left_out = Left::unless(exact);
        return Ok(exact);
    }
    let approx = cx.env.mana_approx;
    let outer = core::mem::take(&mut cx.env.cond_read);
    let always = core::mem::take(&mut cx.env.cond_always);
    let fields = core::mem::take(&mut cx.env.cond_fields);
    let out = core::mem::replace(&mut cx.env.left_out, Left::NONE);
    let walked = super::try_potential_into_without_life(
        cx,
        seat,
        ([None, None], None, None),
        (0, 0),
        (s, Some(&mut *met), memo),
    );
    (met.cond, met.always) = (cx.env.cond_read, cx.env.cond_always);
    met.fields = cx.env.cond_fields;
    met.left_out = core::mem::replace(&mut cx.env.left_out, out);
    cx.env.cond_read |= outer;
    cx.env.cond_always |= always;
    cx.env.cond_fields |= fields;
    walked?;
    let exact = super::super::afford::Afford::exact_of(s, approx, cx.env.mana_approx);
    if let Some(k) = key {
        super::cache::store_supply(cx, seat, k, s, met, exact);
    }
    if !exact {
        met.left_out = Left::UNKNOWN;
    }
    Ok(exact)
}

/// The sources a walk left out or counted for less than they could add: up to four, each the slot
/// plus one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Left(u64);

impl Left {
    /// None left out.
    pub const NONE: Self = Self(0);
    /// More than four, or not known which.
    pub const UNKNOWN: Self = Self(u64::MAX);
    /// Nothing left out when the supply is `exact`.
    pub(crate) const fn unless(exact: bool) -> Self {
        if exact { Self::NONE } else { Self::UNKNOWN }
    }
    /// Notes the source in `slot`.
    #[cold]
    pub(crate) fn note(&mut self, slot: u16) {
        if self.slots().any(|s| s == slot) {
            return;
        }
        let n = self.slots().count() as u32;
        *self = match (n, slot.checked_add(1)) {
            (0..4, Some(s)) => Self(self.0 | u64::from(s) << (16 * n)),
            _ => Self::UNKNOWN,
        };
    }
    /// The slots noted.
    fn slots(self) -> impl Iterator<Item = u16> {
        let at = move |k: u32| (self.0 >> (16 * k)) as u16;
        (0..4).map(at).take_while(|&s| s != 0).map(|s| s - 1)
    }
}

/// What a potential walk read besides the seat's mana sources, so that a caller
/// knows whether the walk less some slots would be another one
/// (`afford::less`).
pub(crate) struct Met {
    /// The permanents and cards some cost leg of a mana ability looked at as
    /// something to pay with (CR 118.10); `None` when no leg asked.
    seen: Option<[u32; SLOT_WORDS]>,
    /// The sources whose legs could add more, and how many ([`Self::askers`]).
    askers: ([u16; ASKERS], u8),
    /// Whether "tapped for mana" triggers of the seat added mana
    /// (`manatrig::bonus`): that walk's own legs are in `seen`.
    pub(crate) triggers: bool,
    /// Whether a source was changed for another (`convert`), which reads
    /// sources the walk did not name.
    starved: bool,
    /// What could give the seat more mana than the supply and what the legs looked at show: the
    /// sources left out (`Env::left_out`), or recorded narrower than they are. Unknown unless told.
    pub(crate) left_out: Left,
    /// What the sources noted could add (`question::reach`): once it was asked for, and `None` in it
    /// when it is not known.
    pub(crate) reach: Option<Option<Reach>>,
    /// Whether some ability with a tap leg was claimed for ([`Self::taps_again`]).
    taps: bool,
    /// How many objects the cost legs of the walk took: none of them makes mana, so none was
    /// wanted twice (CR 118.3). `u8::MAX` where one does, or a tap leg found nothing left to take.
    helpers: u8,
    /// Whether some life-cost mana ability got less than its life covers
    /// because another took the life first (CR 119.4): a payment the supply
    /// does not cover may be covered by a walk for that payment alone
    /// ([`super::pays_for_life`]).
    pub(crate) life_short: bool,
    /// Whether one of the mana abilities pays life, and all of them could take more than there is, as a
    /// cost or as they resolve (CR 119.4): the walk may have counted some life twice.
    pub(crate) life_tight: bool,
    /// Whether a ready test of the walk read an activation condition (CR
    /// 602.5b; [`try_potential_met`]): the move of a card being cast may
    /// change its answer (CR 601.2a). True unless known.
    pub(crate) cond: bool,
    /// Whether the walk read something the move of a card being cast changes
    /// whatever the board reads (`Env::cond_always`: a count of a hand or of
    /// exile, a graveyard total, a counted mana amount or branch, the empty
    /// stack a sorcery-speed ability needs). True unless known.
    pub(crate) always: bool,
    /// The characteristics those conditions and the cost legs' ready tests read
    /// (`Env::cond_fields`). All unless known.
    pub(crate) fields: gx_state::event::chars_field::FieldMask,
}
impl Met {
    /// Nothing walked yet. No constant: a constant's unused set would be copied.
    #[inline]
    pub(crate) const fn new() -> Self {
        Self {
            seen: None,
            askers: ([0; ASKERS], 0),
            triggers: true,
            starved: true,
            left_out: Left::UNKNOWN,
            reach: None,
            taps: true,
            helpers: u8::MAX,
            life_short: false,
            life_tight: false,
            cond: true,
            always: true,
            fields: gx_state::event::chars_field::FieldMask::MAX,
        }
    }
    /// Notes a walk over sources with no cost leg at all.
    #[inline]
    pub(crate) fn note_plain(&mut self) {
        (self.triggers, self.starved) = (false, false);
        (self.life_short, self.life_tight) = (false, false);
        self.askers.1 = 0;
        (self.taps, self.helpers) = (false, 0);
        (self.left_out, self.reach) = (Left::NONE, None);
        (self.cond, self.always, self.fields) = (false, false, 0);
        self.seen = None;
    }
    /// Whether this `Met` equals [`Self::note_plain`]: no cost leg looked at
    /// any slot, no mana triggers fired, no life-budget shortfall, and no
    /// activation condition was read.
    #[inline]
    pub(in crate::control) fn is_plain(&self) -> bool {
        !self.triggers
            && !self.life_short
            && !self.life_tight
            && self.left_out == Left::NONE
            && !self.cond
            && !self.always
            && self.fields == 0
            && !self.took_any()
    }
    /// Notes what the walk with `budget` met. In place: the set is copied only
    /// when a leg asked, and most walks have no such leg.
    #[inline]
    pub(super) fn note(
        met: Option<&mut Self>,
        budget: &Budget<'_>,
        (triggers, tight): (Option<Option<[u32; SLOT_WORDS]>>, bool),
    ) {
        let Some(m) = met else { return };
        (m.triggers, m.starved) = (triggers.is_some(), budget.starved());
        (m.taps, m.helpers, m.reach) = (budget.tap_leg(), budget.helpers(), None);
        (m.life_short, m.life_tight) = (budget.life.short, tight);
        m.seen = budget.seen();
        match budget.askers() {
            (_, 0) => m.askers.1 = 0,
            askers => m.askers = askers,
        }
        // What the trigger walk's own legs looked at is read too.
        if let Some(Some(b)) = triggers {
            let s = m.seen.get_or_insert([0; SLOT_WORDS]);
            s.iter_mut().zip(b).for_each(|(a, b)| *a |= b);
        }
    }
    /// Whether the walk read characteristics it does not note in
    /// [`Self::fields`]: a cost leg looked at candidates, a mana trigger added
    /// mana, or a source was changed for another (CR 601.2a; the moved test of
    /// a hand cast, `cast::list_help::hold`).
    pub(crate) fn reads_unnoted(&self) -> bool {
        self.starved || self.triggers || self.seen.is_some()
    }
    /// Whether a source was changed for another, or any slot was looked at as
    /// something a mana ability's cost leg may pay with.
    pub(crate) fn took_any(&self) -> bool {
        self.starved
            || self
                .seen
                .as_ref()
                .is_some_and(|s| s.iter().any(|&w| w != 0))
    }
    /// Whether a source was changed for another, or some slot of `set` was
    /// looked at as something to pay with.
    pub(crate) fn took(&self, set: &[u32; SLOT_WORDS]) -> bool {
        self.starved || self.looked(set)
    }
    /// Whether a source was changed for another, or `slot` was looked at as
    /// something a mana ability's cost leg may pay with.
    pub(crate) fn took_slot(&self, slot: u16) -> bool {
        self.starved || self.saw(slot)
    }
    /// Whether `slot` was looked at as something a mana ability's cost leg may
    /// pay with ([`Self::took_slot`] without a changed source).
    pub(crate) fn saw(&self, slot: u16) -> bool {
        self.seen.as_ref().is_some_and(|s| {
            s.get(usize::from(slot) / 32)
                .is_some_and(|&w| w & (1 << (slot % 32)) != 0)
        })
    }
    /// What a payment the walk did not cover may be walked again for
    /// ([`super::pays_again`]): it was short of life, or [`Self::taps_again`].
    pub(crate) fn walks_again(&self) -> bool {
        self.life_short || self.taps_again()
    }
    /// Whether some leg looked at something to pay with, an ability with a
    /// tap leg was claimed for, and no mana trigger added mana: a tap leg may
    /// choose otherwise ([`super::pays_for_taps`]).
    pub(crate) const fn taps_again(&self) -> bool {
        self.taps && !self.triggers && self.seen.is_some()
    }
    /// Whether a "tapped for mana" trigger added mana beside legs that looked at something to pay with: its
    /// own source may be among that (`manatrig::given_up`).
    pub(crate) const fn hears_beside_legs(&self) -> bool {
        self.triggers && self.seen.is_some()
    }
    /// How many objects the cost legs took, where they shared none with another cost
    /// ([`Self::helpers`]).
    pub(crate) fn helped(&self) -> Option<u32> {
        (self.helpers != u8::MAX).then_some(self.helpers.into())
    }
    /// Whether two mana abilities may have been counted with one permanent for both (CR 118.3).
    #[inline]
    pub(crate) const fn taps_twice(&self) -> bool {
        self.helpers == u8::MAX && self.taps_again()
    }
    /// The slots a leg looked at, when [`Self::taps_again`].
    pub(crate) fn alts(&self) -> Option<&[u32; SLOT_WORDS]> {
        self.seen.as_ref().filter(|_| self.taps_again())
    }
    /// Whether [`Self::contested`] could be anything but 0, without a count.
    #[inline(always)]
    pub(crate) fn wants(&self) -> bool {
        self.seen.is_some() || self.starved || self.wants_life() || self.left_out != Left::NONE
    }
    /// Whether one mana ability could want life that the walk gave another, or life that another gives (CR
    /// 119.4, 601.2g).
    #[inline(always)]
    const fn wants_life(&self) -> bool {
        self.life_short || self.life_tight
    }
    /// How many objects a leg looked at, one more for a source changed for another, one for life
    /// that is or could be short and one for sources left out: 0 when the walk gave nothing to one
    /// cost that another could use (`question::ask`).
    pub(crate) fn contested(&self) -> u32 {
        let seen = self.seen.as_ref();
        let n = seen.map_or(0, |s| s.iter().map(|w| w.count_ones()).sum());
        n + u32::from(self.starved)
            + u32::from(self.wants_life())
            + u32::from(self.left_out != Left::NONE)
    }
    /// The sources whose cost legs could add more than was counted and those left out; `None` where
    /// what they could add is not known: too many of them, a "tapped for mana" trigger, or life that
    /// is or could be short.
    pub(crate) fn askers(&self) -> Option<impl Iterator<Item = u16> + '_> {
        let (slots, n) = &self.askers;
        let known = !self.triggers && !self.wants_life() && self.left_out != Left::UNKNOWN;
        let slots = slots.get(..usize::from(*n)).filter(|_| known)?;
        Some(slots.iter().copied().chain(self.left_out.slots()))
    }
    /// The slots of the objects a leg looked at.
    pub(crate) fn objects(&self) -> impl Iterator<Item = u16> + '_ {
        let words = self.seen.iter().flatten().enumerate();
        words.filter(|(_, w)| **w != 0).flat_map(|(k, &w)| {
            let mut left = w;
            core::iter::from_fn(move || {
                let b = (left != 0).then(|| left.trailing_zeros() as u16);
                left &= left.wrapping_sub(1);
                b.map(|b| k as u16 * 32 + b)
            })
        })
    }
    /// Whether some leg looked at anything to pay with.
    #[inline]
    pub(crate) fn looked_any(&self) -> bool {
        self.seen.is_some()
    }
    pub(super) fn looked(&self, set: &[u32; SLOT_WORDS]) -> bool {
        self.seen
            .as_ref()
            .is_some_and(|s| s.iter().zip(set).any(|(a, b)| a & b != 0))
    }
}
