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
//! with each of them ([`pairing::again`]): that only adds to the list. So does the payment
//! judge, asked where a test hides an ability ([`judged`]).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    Afford, Bar, Ctx, FrameRef, GameStore, StepError, ability_of, mana_mask, pay, plain,
    potential::{free, manatrig},
    room,
    tap_cost::{TapCost, another, given, pairing},
    try_ready_in, walk,
};
use crate::control::question::after::After;
use crate::legal::Sink;
use crate::mana::{self};

mod cache;
use cache::SacCache;
pub(crate) mod judged;
pub(crate) mod losing;
use losing::{Eats, Listed, beside_own};

/// What a window's list is for besides the total: what the activation paid for still taps, the frame,
/// and the answers that lose it.
pub(crate) type Paid<'a> = (Option<&'a TapCost>, Option<FrameRef>, Option<&'a After>);

/// One window listing's state: the pool test, the readiness cache, the
/// "supply without this source" cache and the plain-ability memo.
struct Lister<'a> {
    bar: &'a Bar,
    total: &'a crate::cost::WidePips,
    /// The pool pays `total` now: nothing is a dead end but by [`Self::due`].
    pooled: bool,
    /// The permanents the activation being paid still has to tap (CR 602.2b, 601.2h).
    due: Option<&'a TapCost>,
    /// The seat's "tapped for mana" triggers ([`manatrig::adds_on_tap`]), read once.
    heard: Option<bool>,
    /// Abilities of the source being read that the first supply does not pay after, where
    /// a tap cost could take another permanent.
    retry: u64,
    /// Abilities of the source just read that a test took out of the list.
    hid: u64,
    /// The undo buffer is short of room: `room::withholds` is asked. Not for an answer,
    /// which names what was listed.
    short: bool,
    /// Whether some cost can take a permanent that is tapped ([`pairing::takes_tapped`]),
    /// read once, when an ability with `{T}` fails.
    taken: Option<bool>,
    af: Afford,
    cache: SacCache,
    memo: plain::Memo,
    /// The frame that is paid, for the judge ([`judged`]); `None` where it reads none.
    frame: Option<FrameRef>,
    /// Abilities of the source being read that could be activated.
    seen: u64,
    /// What the judge says of the payment, once asked.
    said: Option<judged::Said>,
    /// Whether an ability is listed that no test says the total stays payable after, beside another of
    /// the same source: each gives up a use of it, or a choice of colour, that the rest may need.
    loose: bool,
    /// Abilities of the source being read that the judge was asked about.
    told: u64,
    /// What the judge has been asked for a source the payment gives up ([`given::leaves`]).
    asked: Option<given::Seen>,
    /// What the abilities read so far could use up.
    eats: Eats,
}

impl<'a> Lister<'a> {
    fn new<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        bar: &'a Bar,
        total: &'a crate::cost::WidePips,
        (admit, tap_pay): (u128, Option<crate::control::cast::convoke::TapPay>),
        (due, frame): (Option<&'a TapCost>, Option<FrameRef>),
    ) -> Self {
        Self {
            bar,
            total,
            due,
            pooled: mana::plan(&mana::pool(cx.g, seat), total, admit).is_some(),
            heard: None,
            retry: 0,
            hid: 0,
            short: room::short(cx.g),
            taken: None,
            af: Afford::new(),
            cache: SacCache::new(admit, tap_pay),
            memo: plain::Memo::new(),
            frame,
            seen: 0,
            said: None,
            told: 0,
            loose: false,
            asked: None,
            eats: Eats::default(),
        }
    }

    /// [`Self::source`], as the judge corrects it where the payment gives up a source that can be
    /// tapped first ([`Self::judged`]), and the abilities that a test hid and that surely pay
    /// ([`judged::Plan::rows`]).
    #[inline]
    fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        want: u64,
    ) -> Result<u64, StepError> {
        (self.seen, self.told) = (0, 0);
        let mut listed = self.source(cx, seat, slot, want)?;
        // A pool that pays needs no further mana.
        if self.pooled {
            return Ok(listed);
        }
        if listed | self.hid != 0 && self.bar.given().is_some() {
            listed = self.judged(cx, (seat, slot), want, listed)?;
        }
        let hid = self.seen & !listed & !self.told;
        Ok(listed | self.told(cx, seat, slot, hid)?.0)
    }

    /// Notes ability `bit` of `slot`, `ab`, which could be activated now; whether the bar keeps it.
    fn kept<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        bit: u64,
        slot: u16,
        ab: &gx_prog::spell::Ability<'_>,
    ) -> bool {
        self.seen |= bit;
        self.bar.bars(cx, slot, ab)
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
        // Whether one is listed that is neither tested nor costs {T} alone.
        let mut other = false;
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
                let Some((ab, own)) = plain::ability_in(cx, at, slot, i) else {
                    break;
                };
                if !(own && plain::is_plain(prog, &ab)) {
                    self.eats.note(&ab);
                    losing::note_giver(cx, slot, bit, &mut self.eats);
                    if !ab.mana
                        || (self.short && room::withholds(&ab))
                        || !try_ready_in(cx, seat, slot, &ab, true, &mut self.af, 0)?
                        || !super::costs::outer::spares_outer(cx, (seat, slot), &ab, self.bar)
                        || self.kept(cx, bit, slot, &ab)
                        || room::drops(cx, &ab)
                    {
                        continue;
                    }
                    if !super::costs::sacrifices_self(&ab) {
                        listed |= bit;
                        let shape = free(&ab) || super::potential::coupled::shaped(&ab);
                        if ab.tap && shape {
                            shared |= bit;
                        } else {
                            other = true;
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
            let can = u64::from(pay::can_tap(cx, slot)) << i;
            self.seen |= can;
            let on = if self.bar.bars_plain(slot) { 0 } else { can };
            (listed, shared) = (listed | on, shared | on);
        }
        if self.retry != 0 {
            // Not in `sacs`: what it finds only adds to the list.
            listed |= self.again(cx, seat, slot, at)?;
        }
        if self.pooled && self.due.is_some() {
            return self.beside_due(cx, seat, slot, listed);
        }
        self.loose |= other && !self.pooled && want.count_ones() >= 2;
        let many = (shared | sacs).count_ones() >= 2;
        let all = listed;
        self.hid = 0;
        // A tap of another permanent gives that permanent's mana up too, so such an
        // ability is tested as a sacrificing one is, also when it is the only one.
        if helped != 0 && !self.pooled {
            let (live, dead) = self.helped(cx, seat, slot, (at, helped))?;
            listed &= !dead;
            // One with no `{T}` gives up none of the source's other abilities.
            sacs |= live & shared;
            shared &= !(live | dead);
        }
        self.hid = all & !listed;
        if self.pooled || shared == 0 || !many {
            return Ok(listed);
        }
        listed &= !self.one_tap(cx, (seat, slot, at), shared, sacs)?;
        self.hid = all & !listed;
        Ok(listed)
    }

    /// `listed` ([`Self::source`]) as the payment judge corrects it where the payment gives up a
    /// source that can be tapped first ([`given::leaves`]). What the test lists while that source
    /// is kept is not lost because another ability of `slot` may tap it.
    #[cold]
    #[inline(never)]
    fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
        want: u64,
        listed: u64,
    ) -> Result<u64, StepError> {
        // Engine point (wrong): the test hides it because of the new one.
        let kept = if self.hid == 0 || gx_state::mutant::on("pay-window-lone-sibling-hidden") {
            0
        } else {
            let (bar, how) = (
                self.bar.source_kept(),
                (self.cache.admit, self.cache.tap_pay),
            );
            let mut l = Lister::new(cx, seat, &bar, self.total, how, (self.due, None));
            l.source(cx, seat, slot, want)? & self.hid
        };
        given::leaves(
            cx,
            self.bar,
            (seat, slot),
            (listed | kept, self.hid & !kept),
            &mut self.asked,
        )
    }

    /// Of two or more abilities `shared` on one `{T}` of the permanent in `slot` (its face `at`),
    /// those that lose: tapping for one gives the others up, so each is tested as a sacrificing
    /// one is. `sacs`: those of its other abilities that pay.
    fn one_tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot, at): (u8, u16, Option<(u16, u8)>),
        shared: u64,
        sacs: u64,
    ) -> Result<u64, StepError> {
        let (mut keep, mut left) = (0u64, shared);
        while left != 0 {
            let i = left.trailing_zeros() as u8;
            left &= left - 1;
            let Some((ab, _)) = plain::ability_in(cx, at, slot, i) else {
                break;
            };
            if self.keeps(cx, seat, slot, (i, &ab))? {
                keep |= 1u64 << i;
            }
        }
        // None keeps `total` payable, and no sacrificing one does: all are
        // listed, as for a source the test does not reach.
        let none = keep == 0 && sacs == 0;
        if !none && self.retry != 0 {
            keep |= self.again(cx, seat, slot, at)?;
        }
        self.retry = 0;
        self.loose |= none;
        Ok(if none { 0 } else { shared & !keep })
    }

    /// Of the abilities `listed` of `slot`, beside a pool that pays, those that leave
    /// enough for what the activation still taps ([`TapCost::due_after`]).
    #[cold]
    #[inline(never)]
    fn beside_due<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        listed: u64,
    ) -> Result<u64, StepError> {
        match self.due {
            // The wrong engine (scoped point `PooledTapCostUntested`) tests nothing then.
            Some(due) if !gx_state::mutant::on("pay-window-pooled-tap-cost-untested") => {
                let how = (self.total, self.cache.admit);
                due.due_after(cx, seat, (slot, listed), self.bar, how)
            }
            _ => Ok(listed),
        }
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
        if !ok && (self.cache.met.alts().is_some() || self.left(cx, (seat, slot), ab)?) {
            self.retry |= 1u64 << i;
        }
        Ok(ok)
    }

    /// Whether `ab` leaves its source tapped where another cost can still take it.
    fn left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
        ab: &gx_prog::spell::Ability<'_>,
    ) -> Result<bool, StepError> {
        if super::question::after::uses_up(cx, slot, ab) {
            return Ok(false);
        }
        match self.taken {
            Some(t) => Ok(t),
            None => Ok(*self.taken.insert(pairing::takes_tapped(cx, seat)?)),
        }
    }

    /// Those of [`Self::retry`], abilities of `slot`, that the total stays payable after by the
    /// judge's answer; where it has none, that another pairing of a tap cost and a permanent pays
    /// after ([`pairing::again`]).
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
        let (pays, open) = self.told(cx, seat, slot, open)?;
        if open == 0 {
            return Ok(pays);
        }
        let how = (self.total, self.cache.admit);
        Ok(pays | pairing::again(cx, seat, (slot, at, open), self.bar, how)?)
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
    let how = (admit, None);
    try_list_paying_for_tap_pay(cx, seat, bar, total, how, (None, None, None), (None, sink))
        .map(|_| ())
}

/// Like [`try_list_paying_for`], accounting for tap-pay (convoke/improvise)
/// permanents other than the given-up source when `tap_pay` names a
/// `TAP_PAY` face (CR 702.51a, 702.126a). What the abilities it read could use up ([`Eats`]); a list
/// that stopped early has not read them all ([`losing::all`]).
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
    (due, frame, lost): Paid<'_>,
    (mut listed, sink): (Option<&mut Listed>, &mut Sink),
) -> Result<Eats, StepError> {
    let total = total.wide();
    let mut l = Lister::new(cx, seat, &bar, &total, how, (due, frame));
    walk(cx, seat, true, true, |cx, slot, want| {
        let want = beside_own(cx, &bar, slot, want);
        if want == 0 {
            return Ok(true);
        }
        let offered = losing::kept(lost, slot, l.offered(cx, seat, slot, want)?);
        if let Some(listed) = &mut listed {
            listed.note(slot, offered);
        }
        Ok(losing::push(slot, offered, sink))
    })?;
    l.eats.loose = l.loose;
    Ok(l.eats)
}

/// Whether the window whose locked total is `total` lists ability `i` of the
/// permanent in `slot` ([`try_list_paying_for_tap_pay`]'s test for one
/// ability): what an answer naming it must pass besides being activatable,
/// so the window accepts exactly what it lists (CR 601.2g, 605.3a). `None` where it does not, else
/// [`Lister::loose`]. `frame` is the one paid, for the judge ([`judged`]).
pub(crate) fn try_lists<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: Bar,
    total: &impl crate::cost::PipCost,
    how: (u128, Option<crate::control::cast::convoke::TapPay>),
    (due, frame): (Option<&TapCost>, Option<FrameRef>),
    (slot, i): (u16, u8),
) -> Result<Option<bool>, StepError> {
    let want = mana_mask(cx, slot)?;
    let bit = 1u64.checked_shl(i.into()).unwrap_or(0);
    let want = beside_own(cx, &bar, slot, want);
    if want & bit == 0 {
        return Ok(None);
    }
    // The only mana ability of its source, and it keeps the source: listed
    // whenever it is activatable, which the caller has checked.
    let prog = cx.env.derive.prog;
    if want == bit
        && due.is_none()
        && bar.given().is_none()
        && ability_of(cx.g, &*cx.d, prog, slot, i).is_some_and(|ab| {
            !super::costs::sacrifices_self(&ab)
                && !another::taps_another(&ab)
                && !bar.bars(cx, slot, &ab)
                && super::costs::outer::spares_outer(cx, (seat, slot), &ab, &bar)
        })
    {
        return Ok(Some(false));
    }
    let total = total.wide();
    let mut l = Lister::new(cx, seat, &bar, &total, how, (due, frame));
    l.short = false;
    // The judge reads the source's other abilities too, as when they were listed.
    let on = l.offered(cx, seat, slot, want)? & bit != 0;
    Ok(on.then_some(l.loose))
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
