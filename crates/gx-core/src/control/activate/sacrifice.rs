//! `gx-core::control::activate::sacrifice`: the mana abilities that give
//! their own source up (by sacrificing it, or by tapping a source that has
//! another `{T}` mana ability), offered and chosen only while the total stays
//! payable (CR 601.2g, 601.2h, 605.3a, 602.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! The potential counts such a source as one unit, so a listing may say a
//! cast is payable only through it. Activating it is irreversible inside the
//! payment (the source is gone, or tapped), so the window lists an ability of
//! it, and automatic payment picks a sacrificing one, only when the pool, what
//! the ability adds and the potential of every other source still pay the
//! locked total. A flexible source (one ability per colour) therefore offers
//! the colours that pay and no other, a source that adds one mana or, under a
//! condition, two offers the two when the total needs both, and a payment the
//! potential says can be made never ends in a dead window.
//!
//! The two kinds differ in one way. A sacrificing ability that does not keep
//! the total payable is never listed. A `{T}` ability is tested only against
//! its source's other `{T}` and sacrificing mana abilities, and when none of
//! them keeps the total payable they are all listed, as they were before the
//! test existed: that is the window of a cost nothing can pay (it lists
//! `ABANDON` too), or a source whose mana the potential undercounts (a
//! "tapped for mana" trigger, CR 106.12a), and in neither does the test know
//! better than the seat.
//!
//! The potential gives each tap cost of a source one permanent before it knows the
//! total. Where it could give another, an ability it does not pay after is asked again
//! with each of them ([`pairing::again`]): that only adds to the list.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Afford, Bar, Ctx, GameStore, Met, StepError, ability_of, mana_mask, operand, pay, plain,
    potential::{SlotPot, chosen_ty, free, life_cost, manatrig, merge_all},
    tap_cost::{another, pairing},
    try_potential_into_without_life, try_ready, try_ready_in, walk,
};
use crate::legal::{Sink, class, code};
use crate::mana::{self, Supply};

/// Lazily-built [`SlotPot`] with a one-slot cache so testing all abilities of
/// one flexible sacrificing source computes "supply without `slot`" once in
/// O(1) instead of rescanning the battlefield per candidate (issue #805).
struct SacCache {
    pot: SlotPot,
    built: bool,
    cached: Option<(u16, u32, Supply)>,
    /// What the walk of `cached` met; nothing when it was read off `pot`, whose sources
    /// then have no cost another permanent pays.
    met: Met,
    admit: u128,
    tap_pay: Option<crate::control::cast::convoke::TapPay>,
}

impl SacCache {
    const fn new(admit: u128, tap_pay: Option<crate::control::cast::convoke::TapPay>) -> Self {
        Self {
            pot: SlotPot::empty(),
            built: false,
            cached: None,
            met: Met::new(),
            admit,
            tap_pay,
        }
    }

    fn without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        bar: &Bar,
        extra_life: u32,
    ) -> Result<Supply, StepError> {
        if let Some((s, life, sup)) = self.cached
            && s == slot
            && life == extra_life
        {
            return Ok(sup);
        }
        if extra_life > 0 {
            let mut sup = Supply::of([0; gx_state::event::mana::CELLS]);
            try_potential_into_without_life(
                cx,
                seat,
                (
                    [Some(slot), bar.reserved()],
                    bar.lost.as_ref(),
                    bar.outer_reserved(),
                ),
                (extra_life, 0),
                (&mut sup, Some(&mut self.met), None),
            )?;
            self.cached = Some((slot, extra_life, sup));
            return Ok(sup);
        }
        if !self.built {
            self.pot.build(cx, seat, bar)?;
            self.built = true;
        }
        let sup = match self.pot.without_slot(cx, seat, slot, bar.lost.as_ref())? {
            Some(s) => s,
            None => {
                let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
                try_potential_into_without_life(
                    cx,
                    seat,
                    (
                        [Some(slot), bar.reserved()],
                        bar.lost.as_ref(),
                        bar.outer_reserved(),
                    ),
                    (0, 0),
                    (&mut s, Some(&mut self.met), None),
                )?;
                s
            }
        };
        self.cached = Some((slot, 0, sup));
        Ok(sup)
    }

    /// Whether the pool, what `ab` adds and the potential of every source
    /// but `slot` (with `ab`'s life cost subtracted) pay `total`: the test of
    /// an ability that gives `slot` up.
    fn keeps_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        bar: &Bar,
        ab: &gx_prog::spell::Ability<'_>,
        total: &crate::cost::WidePips,
    ) -> Result<bool, StepError> {
        let mut s = self.without(cx, seat, slot, bar, life_cost(ab))?;
        let (chosen, snow, paid) = (
            chosen_ty(cx, slot),
            mana::slot_is_snow(&*cx.d, slot),
            ab.cost != [0; 8],
        );
        let mut added = [0u32; gx_state::event::mana::CELLS];
        // CR 106.1, 605.3a: units each of a colour picked as it resolves are
        // flexible units, as the potential reads them (`potential::each`);
        // `merge_all` reads no constant word from them.
        let each = super::potential::each::shape(ab, snow)
            .filter(|_| !gx_state::mutant::on("pay-window-each-unit-source-unread"));
        let mut words = [0u32; mana::COUPLED_WORDS];
        match &each {
            Some(e) if paid => {
                words[0] =
                    mana::coupled::flex_word(e.key, e.mask, e.n) | mana::coupled::INDEPENDENT;
            }
            Some(e) => {
                let units = [(e.key, e.mask); 8];
                let room = units
                    .get(..usize::from(e.n))
                    .is_some_and(|u| s.flex.push_buckets(u));
                if !room {
                    return Ok(false);
                }
            }
            None => merge_all(
                cx,
                if paid { &mut added } else { &mut s.cells },
                ab,
                seat,
                Some(slot),
                (chosen, snow),
            ),
        }
        // CR 605.1b: the sacrifice runs the "sacrifice" mana triggers that
        // hear it, and their mana is in the pool before the payment goes on.
        if super::costs::sacrifices_self(ab) {
            let into = if paid { &mut added } else { &mut s.cells };
            super::potential::manatrig::sacrifice_units(cx, seat, slot, into)?;
        }
        let own = super::potential::coupled::own_cost_admit(cx, slot)?;
        let ok = |s: &Supply, t: &crate::cost::WidePips| {
            if paid && words[0] != 0 {
                let a = (&ab.cost, &added, words);
                mana::coupled::pays_after_words(s, a, t, (self.admit, own))
            } else if paid {
                mana::coupled::pays_after(s, (&ab.cost, &added), t, (self.admit, own))
            } else {
                mana::pays(s, t, self.admit)
            }
        };
        if ok(&s, total) {
            return Ok(true);
        }
        let Some(cf) = self.tap_pay else {
            return Ok(false);
        };
        let gen_only = crate::control::cast::convoke::units_without(
            cx,
            cf,
            (seat, self.admit),
            Some(slot),
            &mut s,
        )?;
        let mut t = *total;
        t.generic = t.generic.saturating_sub(u16::from(gen_only));
        Ok(ok(&s, &t))
    }
}

/// One window listing's state: the pool test, the readiness cache, the
/// "supply without this source" cache and the plain-ability memo.
struct Lister<'a> {
    bar: &'a Bar,
    total: &'a crate::cost::WidePips,
    /// The pool pays `total` now: nothing is a dead end, nothing is tested.
    pooled: bool,
    /// The seat's "tapped for mana" triggers ([`manatrig::adds_on_tap`]), read once.
    heard: Option<bool>,
    /// Abilities of the source being read that the first supply does not pay after, where
    /// a tap cost could take another permanent.
    retry: u64,
    af: Afford,
    cache: SacCache,
    memo: plain::Memo,
}

impl<'a> Lister<'a> {
    fn new<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        bar: &'a Bar,
        total: &'a crate::cost::WidePips,
        (admit, tap_pay): (u128, Option<crate::control::cast::convoke::TapPay>),
    ) -> Self {
        Self {
            bar,
            total,
            pooled: mana::plan(&mana::pool(cx.g, seat), total, admit).is_some(),
            heard: None,
            retry: 0,
            af: Afford::new(),
            cache: SacCache::new(admit, tap_pay),
            memo: plain::Memo::new(),
        }
    }

    /// The mana abilities of the permanent in `slot` the window lists, as a
    /// mask over `want` (the walk's mask of the abilities worth decoding).
    ///
    /// Every ready, unbarred mana ability is listed but the ones that give
    /// the source up and leave `total` unpayable (see the module docs): a
    /// sacrificing one always, a cost-free `{T}` one when the source has
    /// another that keeps `total` payable. A source with one mana ability
    /// costs what it did before: no test.
    fn source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        want: u64,
    ) -> Result<u64, StepError> {
        let prog = cx.env.derive.prog;
        // `ability_of` is `face_of` then `ability_at`; the face is read once.
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let (card, face) = at.unwrap_or((0, u8::MAX));
        // `listed`: ready and unbarred, less the sacrificing ones that fail
        // the test. `shared`: the listed cost-free `{T}` ones, which give up
        // each other. `sacs`: the listed ones that tap and sacrifice.
        // `helped`: the listed ones whose cost taps other permanents, `{T}` or not.
        let (mut listed, mut shared, mut sacs, mut helped) = (0u64, 0u64, 0u64, 0u64);
        let mut left = want;
        while left != 0 {
            let i = left.trailing_zeros() as u8;
            let bit = 1u64 << i;
            left &= left - 1;
            let key = plain::key(card, face, i);
            // A plain ability (see `plain`), decoded now or before: ready is
            // `{T}`, `bars` is `bars_plain`, and it has no leg.
            // Only a printed one is memoised (a granted one, CR 605.1a, is not).
            if self.memo.get(key).is_none() {
                let Some((ab, own)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
                    break;
                };
                if !(own && plain::is_plain(prog, &ab)) {
                    if !ab.mana
                        || self.bar.bars(slot, &ab)
                        || !try_ready_in(cx, seat, slot, &ab, true, &mut self.af, 0)?
                    {
                        continue;
                    }
                    if !super::costs::sacrifices_self(&ab) {
                        listed |= bit;
                        let shape = free(&ab) || super::potential::coupled::shaped(&ab);
                        if ab.tap && shape {
                            shared |= bit;
                        }
                        helped |= u64::from(shape && another::taps_another(&ab)) << i;
                    } else if self.pooled || self.keeps(cx, seat, slot, (i, &ab))? {
                        listed |= bit;
                        sacs |= u64::from(ab.tap) << i;
                    }
                    continue;
                }
                self.memo.note(key, 0);
            }
            if !self.bar.bars_plain(slot) && pay::can_tap(cx, slot) {
                listed |= bit;
                shared |= bit;
            }
        }
        if self.retry != 0 {
            // Not in `sacs`: what it finds only adds to the list.
            listed |= self.again(cx, seat, slot, at)?;
        }
        let many = (shared | sacs).count_ones() >= 2;
        // A tap of another permanent gives that permanent's mana up too, so such an
        // ability is tested as a sacrificing one is, also when it is the only one.
        if helped != 0 && !self.pooled {
            let (live, dead) = self.helped(cx, seat, slot, (at, helped))?;
            listed &= !dead;
            // One with no `{T}` gives up none of the source's other abilities.
            sacs |= live & shared;
            shared &= !(live | dead);
        }
        if self.pooled || shared == 0 || !many {
            return Ok(listed);
        }
        // Two or more abilities on one `{T}`: tapping for one gives the
        // others up, so each is tested as a sacrificing one is.
        let (mut keep, mut left) = (0u64, shared);
        while left != 0 {
            let i = left.trailing_zeros() as u8;
            let bit = 1u64 << i;
            left &= left - 1;
            let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
                break;
            };
            if self.keeps(cx, seat, slot, (i, &ab))? {
                keep |= bit;
            }
        }
        // None keeps `total` payable, and no sacrificing one does: all are
        // listed, as for a source the test does not reach.
        if keep != 0 || sacs != 0 {
            if self.retry != 0 {
                keep |= self.again(cx, seat, slot, at)?;
            }
            listed &= !(shared & !keep);
        }
        self.retry = 0;
        Ok(listed)
    }

    /// Of the abilities `mask` of `slot`, whose cost taps another permanent, those the
    /// total stays payable after and those it does not ([`another::judge`]). None is
    /// judged for a spell that takes more than mana (convoke, improvise, delve), nor
    /// beside a trigger that adds mana for a tap (CR 106.12a).
    #[cold]
    #[inline(never)]
    fn helped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        (at, mask): (Option<(u16, u8)>, u64),
    ) -> Result<(u64, u64), StepError> {
        let heard = match self.heard {
            Some(h) => h,
            None => *self.heard.insert(manatrig::adds_on_tap(cx, seat)?),
        };
        // Engine point (CR 601.2g, 118.10): the tapped permanent's mana, or the cost it
        // would pay for another source, is counted as still there.
        if heard
            || self.cache.tap_pay.is_some()
            || gx_state::mutant::on("pay-window-helper-still-free")
        {
            return Ok((0, 0));
        }
        another::judge(
            cx,
            seat,
            (slot, at, mask),
            self.bar,
            (self.total, self.cache.admit),
        )
    }

    fn keeps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        (i, ab): (u8, &gx_prog::spell::Ability<'_>),
    ) -> Result<bool, StepError> {
        let ok = (self.cache).keeps_payable(cx, seat, slot, self.bar, ab, self.total)?;
        if !ok && self.cache.met.alts().is_some() {
            self.retry |= 1u64 << i;
        }
        Ok(ok)
    }

    /// Those of [`Self::retry`], abilities of `slot`, that another pairing of a tap cost
    /// and a permanent pays after ([`pairing::again`]).
    #[cold]
    fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        at: Option<(u16, u8)>,
    ) -> Result<u64, StepError> {
        let open = core::mem::take(&mut self.retry);
        // Engine point (CR 601.2g, 605.3a): the walk's own pairing is taken for the only one.
        if gx_state::mutant::on("pay-window-first-pairing-only") {
            return Ok(0);
        }
        let how = (self.total, self.cache.admit);
        pairing::again(cx, seat, (slot, at, open), self.bar, how)
    }
}

/// [`super::list_paying_bar`] for a window whose locked total is `total`: a
/// mana ability that gives its source up is listed only when it keeps `total`
/// payable or the pool already pays (see the module docs).
pub fn list_paying_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    admit: u128,
    sink: &mut Sink,
) {
    let _ = try_list_paying_for(cx, seat, bar, total, admit, sink);
}

/// Fallible [`list_paying_for`]: propagates view-pool capacity stalls (D5).
#[inline]
pub(crate) fn try_list_paying_for<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    admit: u128,
    sink: &mut Sink,
) -> Result<(), StepError> {
    try_list_paying_for_tap_pay(cx, seat, bar, total, (admit, None), sink)
}

/// Like [`try_list_paying_for`], accounting for tap-pay (convoke/improvise)
/// permanents other than the given-up source when `tap_pay` names a
/// `TAP_PAY` face (CR 702.51a, 702.126a).
pub(crate) fn try_list_paying_for_tap_pay<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &impl crate::cost::PipCost,
    how: (u128, Option<crate::control::cast::convoke::TapPay>),
    sink: &mut Sink,
) -> Result<(), StepError> {
    let total = total.wide();
    let mut l = Lister::new(cx, seat, &bar, &total, how);
    walk(cx, seat, true, true, |cx, slot, want| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let mut listed = l.source(cx, seat, slot, want)?;
        while listed != 0 {
            let i = listed.trailing_zeros() as u8;
            listed &= listed - 1;
            if !sink.push(code(class::MANA, operand(slot, i))) {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

/// Whether the window whose locked total is `total` lists ability `i` of the
/// permanent in `slot` ([`try_list_paying_for_tap_pay`]'s test for one
/// ability): what an answer naming it must pass besides being activatable,
/// so the window accepts exactly what it lists (CR 601.2g, 605.3a).
pub(crate) fn try_lists<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &impl crate::cost::PipCost,
    how: (u128, Option<crate::control::cast::convoke::TapPay>),
    (slot, i): (u16, u8),
) -> Result<bool, StepError> {
    let want = mana_mask(cx, slot)?;
    let bit = 1u64.checked_shl(i.into()).unwrap_or(0);
    if want & bit == 0 || bar.reserved() == Some(slot) {
        return Ok(false);
    }
    // The only mana ability of its source, and it keeps the source: listed
    // whenever it is activatable, which the caller has checked.
    let prog = cx.env.derive.prog;
    if want == bit
        && ability_of(cx.g, &*cx.d, prog, slot, i)
            .is_some_and(|ab| !super::costs::sacrifices_self(&ab) && !another::taps_another(&ab))
    {
        return Ok(true);
    }
    let total = total.wide();
    let mut l = Lister::new(cx, seat, &bar, &total, how);
    Ok(l.source(cx, seat, slot, want)? & bit != 0)
}

/// Whether the pool, what `ab` of the permanent in `slot` adds and every other
/// source `bar` leaves pay `total` ([`SacCache::keeps_payable`], once).
pub(super) fn try_keeps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: &Bar,
    (slot, ab): (u16, &gx_prog::spell::Ability<'_>),
    (total, admit): (&crate::cost::WidePips, u128),
) -> Result<bool, StepError> {
    SacCache::new(admit, None).keeps_payable(cx, seat, slot, bar, ab, total)
}

/// Automatic payment's last resort, once the mechanical sources cannot pay
/// alone (a player keeps the artifact when lands suffice): a self-sacrificing
/// mana ability with constant `ADD_MANA` ops only (the op check of
/// `autopay::mechanical`), lowest slot and index first; none when the pool and
/// the sources that sacrifice nothing pay without one (#6520: the seat chooses
/// then, CR 605.3a, 601.2g). One that makes the
/// total payable with the pool and the sources that sacrifice nothing wins;
/// else the first that keeps `total` payable and adds a type the remaining cost
/// needs. A source is never spent for a type the plan does not need.
pub fn first_sacrificing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &[u8; 8],
    admit: u128,
) -> Option<(u16, u8)> {
    try_first_sacrificing(cx, seat, bar, total, admit)
        .ok()
        .flatten()
}

/// Fallible [`first_sacrificing`]: propagates view-pool capacity stalls (D5).
pub(crate) fn try_first_sacrificing<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &impl crate::cost::PipCost,
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    try_first_extra(cx, seat, bar, &total.wide(), admit, false)
}

/// Automatic payment's step after free mechanical sources and before
/// self-sacrificing sources: a non-sacrificing fixed-life mana ability with
/// constant `ADD_MANA` ops only, lowest slot and index first (CR 118.3, 119.4),
/// and none when the rest pays without one ([`rest_pays`], CR 605.3a, 601.2g).
pub(crate) fn try_first_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &impl crate::cost::PipCost,
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    try_first_extra(cx, seat, bar, &total.wide(), admit, true)
}

fn lazy_base<'b, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    base: &'b mut Option<Supply>,
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    all: &[u32; 2 * super::SLOT_WORDS],
) -> Result<&'b mut Supply, StepError> {
    match base {
        Some(sup) => Ok(sup),
        None => {
            let mut sup = Supply::of([0; gx_state::event::mana::CELLS]);
            try_potential_into_without_life(
                cx,
                seat,
                ([bar.reserved(), None], Some(all), bar.outer_reserved()),
                (0, 0),
                (&mut sup, None, None),
            )?;
            Ok(base.insert(sup))
        }
    }
}

fn free_slot_supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    free_slot: &mut Option<(u16, Supply)>,
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    bar: Bar,
    all: &[u32; 2 * super::SLOT_WORDS],
) -> Result<Supply, StepError> {
    if let Some((s, sup)) = *free_slot
        && s == slot
    {
        return Ok(sup);
    }
    let mut sup = Supply::of([0; gx_state::event::mana::CELLS]);
    try_potential_into_without_life(
        cx,
        seat,
        (
            [Some(slot), bar.reserved()],
            Some(all),
            bar.outer_reserved(),
        ),
        (u32::MAX, 0),
        (&mut sup, None, None),
    )?;
    Ok(free_slot.insert((slot, sup)).1)
}

/// Whether the pool and the rest of the sources pay `total` without a life-cost
/// or self-sacrificing one (#6520). Nor does the rest hold a source whose cost
/// gives up another object (rule 5's, whose object the payer picks itself):
/// `all` marks every object lost, so no sacrifice or graveyard exile finds one
/// (`legs::Pools::excluded`). What is left are the free sources the payer spends
/// itself and those whose cost the seat decides (a discard, a tap of other
/// permanents, a mana cost; CR 601.2g). When they pay, no life is needed: the
/// payer pays none and leaves the choice to the seat (CR 605.3a: a mana ability
/// is activated when its player chooses). For a life source it is walked once,
/// on the first ready one; for a sacrifice it is `base` (`lazy_base`), life
/// included, since rule 3 takes life before a permanent. When `base` does not
/// pay, a permanent goes in every payment, and the rest pays too if one rule-5
/// source, given up for an object the payment spends nothing else of, makes up
/// the total without any life (`chosen::try_one_covers`): the life is then
/// needless (#6533), and so is the sacrifice, which would lose a permanent too
/// and maybe the life besides (#6541). While `base` pays, the life is the
/// lesser loss, and rule 5 is left out as before. The answer is kept in `alone`.
fn rest_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    (alone, base): (&mut Option<bool>, &mut Option<Supply>),
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, bar, life_only): (u8, Bar, bool),
    all: &[u32; 2 * super::SLOT_WORDS],
    (total, admit): (&crate::cost::WidePips, u128),
) -> Result<bool, StepError> {
    if gx_state::mutant::on("autopay-takes-needless-source") {
        return Ok(false);
    }
    if let Some(p) = *alone {
        return Ok(p);
    }
    let based = |b: &mut Option<Supply>, cx: &mut Ctx<'_, '_, J, L, G, C>| {
        lazy_base(b, cx, seat, bar, all).map(|s| mana::pays(s, total, admit))
    };
    if !life_only && based(base, cx)? {
        return Ok(*alone.insert(true));
    }
    let mut sup = Supply::of([0; gx_state::event::mana::CELLS]);
    // All life committed (`u32::MAX`): the walk takes no life-cost ability.
    try_potential_into_without_life(
        cx,
        seat,
        ([bar.reserved(), None], Some(all), bar.outer_reserved()),
        (u32::MAX, 0),
        (&mut sup, None, None),
    )?;
    // #6533, #6541: when even the life does not pay without giving up a
    // permanent (`base` short), one rule-5 source whose object nothing else
    // spends may cover the rest; the life or the sacrifice is then needless
    // (CR 605.3a, 601.2g).
    let broken = if life_only {
        gx_state::mutant::on("autopay-pays-life-a-needed-sacrifice-covers")
    } else {
        gx_state::mutant::on("autopay-sacrifices-beside-a-needed-sacrifice")
    };
    let pays = (life_only && mana::pays(&sup, total, admit))
        || ((!life_only || !based(base, cx)?)
            && !broken
            && super::chosen::try_one_covers(cx, (seat, bar), &sup, total, admit)?);
    Ok(*alone.insert(pays))
}

fn try_first_extra<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &crate::cost::WidePips,
    admit: u128,
    life_only: bool,
) -> Result<Option<(u16, u8)>, StepError> {
    let pool = mana::pool(cx.g, seat);
    // Every source's sacrificing abilities, no `{T}` ones.
    let mut all = [0u32; 2 * super::SLOT_WORDS];
    all[..super::SLOT_WORDS].fill(u32::MAX);
    // Computed lazily on the first ready matching source: boards with no
    // life-cost or self-sacrificing mana abilities skip the full-board walk.
    let mut base: Option<Supply> = None;
    let mut cache = SacCache::new(admit, None);
    let mut free_slot: Option<(u16, Supply)> = None;
    let mut alone: Option<bool> = None;
    let (mut closes, mut needed, mut short) = (None, None, None);
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.reserved() == Some(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            let mask = crate::control::cast::autopay::pure_ops_admit(&ab, admit);
            let sac = super::costs::sacrifices_self(&ab);
            let want_kind = if life_only {
                !sac && life_cost(&ab) > 0
            } else {
                sac
            };
            if !(ab.mana
                && want_kind
                && free(&ab)
                // A card to discard or exile is the seat's choice (CR 601.2g).
                && !super::potential::takes_hand(&ab)
                && mask != 0
                && !bar.bars(slot, &ab)
                && try_ready(cx, seat, slot, &ab, true)?
                && bar.outer_reserved().is_none_or(|g| {
                    super::costs::payable_without(cx, seat, slot, &ab, (Some(g), None), 0)
                }))
            {
                continue;
            }
            // The rest pays without a source of this kind: take none (#6520).
            let rest = (&mut alone, &mut base);
            if rest_pays(rest, cx, (seat, bar, life_only), &all, (total, admit))? {
                return Ok(false);
            }
            let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
            let pays = if life_only {
                let mut s = free_slot_supply(&mut free_slot, cx, (seat, slot), bar, &all)?;
                merge_all(cx, &mut s.cells, &ab, seat, Some(slot), src);
                mana::pays(&s, total, admit)
            } else {
                let b = lazy_base(&mut base, cx, seat, bar, &all)?;
                let kept = b.cells;
                merge_all(cx, &mut b.cells, &ab, seat, Some(slot), src);
                let ok = mana::pays(b, total, admit);
                b.cells = kept;
                // `base` holds the source's own `{T}`, which goes with it: made
                // first, or not at all (CR 601.2g, #6735).
                ok && (bar.beside
                    || gx_state::mutant::on("autopay-sacrifices-before-the-tap")
                    || cache.keeps_payable(cx, seat, slot, &bar, &ab, total)?)
            };
            if pays {
                closes = Some((slot, i));
                return Ok(false);
            }
            let useful = |cells| crate::control::cast::autopay::useful(cells, total, mask, admit);
            let want_needed = needed.is_none() && useful(&pool);
            let want_short = if life_only && short.is_none() {
                useful(&lazy_base(&mut base, cx, seat, bar, &all)?.cells)
            } else {
                false
            };
            if (want_needed || want_short)
                && cache.keeps_payable(cx, seat, slot, &bar, &ab, total)?
            {
                needed = needed.or(want_needed.then_some((slot, i)));
                short = short.or(want_short.then_some((slot, i)));
            }
        }
        Ok(true)
    })?;
    Ok(closes.or(short).or(needed))
}
