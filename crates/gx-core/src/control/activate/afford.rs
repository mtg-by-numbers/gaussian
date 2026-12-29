//! `gx-core::control::activate::afford`: whether a seat can pay an
//! ability's mana cost, from its pool or from the mana its sources could
//! still add (CR 602.2b, 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! A cast lists when the pool plus the mana abilities the seat could still
//! activate pay its total; an activation is listed by the same test
//! (CR 602.2b applies 601.2b to 601.2i to activation). The potential is
//! computed once per [`Afford`] and only when an ability's mana cost is
//! more than the pool pays; an ability with `{T}` whose source is itself a
//! mana source gets its own potential less that source, since a source
//! tapped for mana cannot then pay `{T}` (CR 601.2h, 602.5a). That reduced
//! potential is only computed for a cost the full one pays: paying is
//! monotone in the supply, so the full potential rules an ability out first.

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::sacrifice::losing::beside_own;
use super::{
    Ctx, GameStore, Left, Met, StepError, costs, held, try_potential_into_without_life,
    try_potential_met,
};
use crate::control::cast::convoke;
use crate::control::question::{self, ask, offered, reach, twice};
use crate::legal::{class, code};
use crate::mana::{self, Supply};
use gx_state::zone::{self, status};
use gx_view::act_sets;
use gx_view::derive::{Buffer, ViewId};

pub(super) mod fed;
pub(super) mod kept;
mod less;
mod quick;
mod spared;

/// One listing's cached potential: stack only, filled in place on first use so
/// callers whose abilities need no potential never zero `Supply::flex`.
pub(in crate::control) struct Afford {
    pot: Option<(Supply, Met)>,
    /// Whether `pot` is the whole potential with nothing dropped by a declared
    /// limit (see [`is_exact`]).
    exact: bool,
    /// The mana sources `costs::lost_with` may bar for this listing's seat
    /// (its `barrable` set, computed once: the seat's sources and their
    /// abilities do not change while a listing is walked).
    barrable: Option<super::bar::Lost>,
    /// Whether [`ruled_out_first`] has tried the cells-only walk.
    tried: bool,
    /// What the listing's crew costs share, from the first one on.
    pub(super) crew: Option<costs::Crew>,
    /// Plain mana-source memo shared across `MANA` listing and potential walks.
    pub(in crate::control) plain: Option<super::plain::Memo>,
    /// What the plain sources say of the mana abilities' costs ([`quick::quick`]), from the first
    /// one on: most listings have none.
    seen: Option<quick::Seen>,
    /// What `pot` says of the ability [`pays_with_admit`] tested last, where it was asked.
    told: Option<mana::Told>,
}

impl Afford {
    /// An empty cache: no potential computed yet.
    pub(in crate::control) const fn new() -> Self {
        Self {
            pot: None,
            exact: true,
            barrable: None,
            tried: false,
            crew: None,
            plain: None,
            seen: None,
            told: None,
        }
    }

    /// Whether [`judged`] would say no of the ability tested last without asking: the count's no is
    /// certain, and nothing that the walk took could pay for another cost.
    #[inline]
    fn settled(&self) -> bool {
        self.told == Some(mana::Told::Lacks)
            && (self.pot.as_ref())
                .is_some_and(|(pot, met)| !ask::worth(met) && pot.coupled.len == 0)
    }

    /// Whether what was counted last for `ab` is sure: the pool paid, or the walk met sources alone that are
    /// only tapped, and the cost takes nothing that a mana ability could want too.
    pub(super) fn sure(&self, ab: &Ability<'_>) -> bool {
        let plain = |(_, met): &(Supply, Met)| met.is_plain();
        let takes = |l: &Leg| l.kind == leg::LIFE || question::mixed::takes(l.kind);
        self.pot.as_ref().is_none_or(plain) && !ab.costs.iter().any(takes)
    }

    /// Moves a cached `(pot, met, exact)` out for reuse by another listing on the same board.
    #[inline]
    pub(in crate::control) fn take_pot(&mut self) -> Option<(Supply, Met, bool)> {
        self.pot.as_ref()?;
        let (pot, met) = self.pot.take()?;
        Some((pot, met, self.exact))
    }

    /// Stores a computed `(pot, met, exact)` for reuse by later listings on the same board.
    #[inline]
    pub(in crate::control) fn put_pot(&mut self, pot: Supply, met: Met, exact: bool) {
        self.pot = Some((pot, met));
        self.exact = exact;
    }

    /// Whether a potential walk produced an exact supply (no approximation or full cells).
    #[inline]
    pub(in crate::control) fn exact_of(pot: &Supply, before: u32, after: u32) -> bool {
        is_exact(pot, before, after)
    }
}

/// Whether `seat` pays `ab`'s mana cost for the permanent in `slot`: the
/// pool pays it (the first test); else, for a non-mana ability only, the seat's
/// potential pays it. A mana ability begun with priority is [`pays_in`]'s; inside
/// a payment its mana cost is paid from the pool alone: the payer floats that mana
/// first, so no window opens inside a window.
#[inline]
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if ab.cost == [0; 8] {
        return Ok(true);
    }
    pays_non_zero(cx, seat, slot, ab, af)
}

/// [`pays`], but a mana ability with a mana cost and no `{T}` is tested where
/// it stands ([`fed::pays`], CR 605.3a, 113.7a): a payment window may let one
/// in that its own window pays. Nothing `ab`, at place `at`, takes pays twice ([`counted_twice`]);
/// what the walk does not pay for the judge may ([`judged`]; `at` 0 asks nothing).
/// `paying`: the ability is asked about to pay for something else.
#[inline(always)]
pub(super) fn pays_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
    paying: bool,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if ab.cost == [0; 8] {
        return Ok(true);
    }
    if ab.mana && !paying && fed::first(cx) {
        return pays_windowed(cx, (seat, slot), ab, af);
    }
    if fed::shaped(ab) {
        return fed::pays(cx, (seat, slot), ab, af);
    }
    af.told = None;
    if pays_non_zero(cx, seat, slot, ab, af)? {
        return Ok(!counted_twice(cx, (seat, slot, at), ab, af)
            || costs::could_tap_own(ab) && question::taps_own(cx, (seat, slot), ab));
    }
    if let Some(n) = super::stages::helps(ab) {
        return helped(cx, (seat, slot, at), (ab, n), af);
    }
    Ok(at != 0
        && (!af.settled() && judged(cx, (seat, slot, at - 1), ab, af)
            || costs::could_tap_own(ab) && question::taps_own(cx, (seat, slot), ab)))
}

/// Whether the untapped artifacts and creatures that may help to pay for `n` generic mana of `ab`, at place
/// `at` as [`pays_in`] has it, pay with the mana there is (CR 701.67a). The search says so, which knows what
/// else each of them is wanted for; where it does not, their count.
#[cold]
#[inline(never)]
pub(super) fn helped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    (ab, n): (&Ability<'_>, u8),
    af: &mut Afford,
) -> Result<bool, StepError> {
    if let Some(i) = at.checked_sub(1)
        && let Some(ok) = offered::activation(cx, seat, (slot, i))
    {
        return Ok(ok);
    }
    full(cx, seat, af)?;
    let Some((pot, _)) = &af.pot else {
        return Ok(false);
    };
    let total = if reduces_each(ab) {
        costs::reduce::cost(cx, seat, slot, ab)
    } else {
        ab.cost
    };
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    let who = (seat, ab.tap.then_some(slot));
    let tp = convoke::TapPay::ability(n, (slot, ab.tap));
    convoke::pays_slow_granted(cx, who, tp, pot, &total, admit)
}

/// Whether the walk pays for `ab`, at place `at` (its index plus one) of the object in `slot`, only
/// with something its own cost or another mana ability takes too (CR 118.3, 119.4;
/// `question::twice`): the judge, asked where a mana ability could want the same thing, surely says
/// no.
#[inline(always)]
pub(super) fn counted_twice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16, u8),
    ab: &Ability<'_>,
    af: &Afford,
) -> bool {
    // The pool alone paid where no potential was walked.
    let Some((_, met)) = &af.pot else {
        return false;
    };
    let looked = met.looked_any();
    let own = |l: &Leg| {
        matches!(
            l.kind,
            leg::LIFE | leg::FLEX_PIP | leg::REMOVE_COUNTERS_SELF | spell_legs::MANA_COST_OF_SOURCE
        ) || (looked && question::mixed::takes(l.kind))
    };
    (met.life_tight
        || (looked && (met.taps_twice() || met.hears_beside_legs()))
        || ab.costs.iter().any(own))
        && counted_slow(cx, at, ab, (af, met))
}

#[cold]
#[inline(never)]
fn counted_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, at): (u8, u16, u8),
    ab: &Ability<'_>,
    (af, met): (&Afford, &Met),
) -> bool {
    let Some(i) = at.checked_sub(1).filter(|_| !ab.mana) else {
        return false;
    };
    let takes = ab
        .costs
        .iter()
        .fold(twice::Takes::default(), twice::Takes::and);
    if takes.life == 0
        && !met.life_tight
        && !met.hears_beside_legs()
        && !super::flex::any(ab)
        && met
            .helped()
            .is_some_and(|w| idle_pay(cx, (seat, slot), ab, w))
    {
        return false;
    }
    let (symbols, n) = super::flex::own_symbols(ab);
    let symbols = symbols.get(..n).unwrap_or(&[]);
    // Counters that a mana ability of the same source could remove too.
    let marks = ab.costs.iter().any(|l| l.kind == leg::REMOVE_COUNTERS_SELF) && beside(cx, slot);
    // What its own cost takes could also make the mana that a mana ability costs (CR 118.3, 601.2g).
    let feeds = takes.n != 0 && af.pot.as_ref().is_some_and(|(pot, _)| pot.coupled.len != 0);
    let shared = marks || feeds || takes.and_symbols(symbols).shared(cx, seat, Some(met));
    if (ab.cost == [0; 8] && n == 0) || !shared {
        return false;
    }
    let own = takes.n + u32::from(ab.tap);
    !(n == 0 && !marks && twice::Sure::of(cx, seat, (None, false)).pay(&ab.cost, own))
        && match offered::activation(cx, seat, (slot, i)) {
            Some(ok) => !ok,
            None => twice::purse(cx, seat).is_some_and(|mut purse| {
                let play = code(class::ACTIVATE, super::operand(slot, i));
                twice::refuses(cx, seat, play, symbols, None, &mut purse)
            }),
        }
}

/// Whether all that the cost of `ab` of `slot` takes is permanents to tap, with enough that make no
/// mana for it and for `wanted` more.
fn idle_pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    wanted: u32,
) -> bool {
    let mut legs = ab.costs.iter().filter(|l| question::mixed::takes(l.kind));
    let Some(l) = legs.next() else {
        return false;
    };
    if l.kind != leg::TAP_UNTAPPED || legs.next().is_some() {
        return false;
    }
    let need = wanted.saturating_add(l.n.into());
    // The first few candidates are enough: with none to spare among them the judge is asked.
    [need.saturating_add(1), 8].into_iter().any(|most| {
        let (mut set, mut n) = ([0u16; 8], 0);
        costs::each_unordered(cx, l, (seat, slot, false, None, None), |c| {
            if let Some(e) = set.get_mut(n) {
                (*e, n) = (c, n + 1);
            }
            n < 8 && (n as u32) < most
        });
        let v = cx.d.view();
        let idle = |c: &&u16| **c != slot && !act_sets::has_mana(&v, usize::from(**c));
        set.iter().take(n).filter(idle).count() as u32 >= need
    })
}

/// Whether the payment judge says that ability `i` of the object in `slot`, `ab`, can be paid
/// for where this listing's walk does not (CR 602.2b, 601.2g; `question::ask`): asked when some
/// cost could need twice what the walk gave once.
#[inline]
pub(super) fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    ab: &Ability<'_>,
    af: &mut Afford,
) -> bool {
    let told = af.told;
    let Some((pot, met)) = af.pot.as_mut().filter(|_| !ab.mana) else {
        return false;
    };
    // CR 601.2f: a reduction lowers what is asked about.
    let t = if reduces_each(ab) {
        costs::reduce::cost(cx, seat, slot, ab)
    } else {
        ab.cost
    };
    let takes = ab.costs.iter().any(|l| question::mixed::takes(l.kind));
    let coupled = pot.coupled.len != 0;
    let worth = (ask::worth(met) && reach::within(cx, (pot, met, 0), &t))
        || (takes || coupled || ab.tap) && {
            // The walk's own test has told it, but for a supply that dropped a unit.
            let told = told.unwrap_or_else(|| {
                // CR 106.6: mana that may not pay for it is none.
                let admit = crate::control::admit::listing(cx, seat, slot, Some(ab));
                mana::told(pot, &t, admit.unwrap_or(mana::any::BARE))
            });
            // An own cost that takes nothing needs the judge only where the walk's search ended early,
            // or where the walk leaves out a source that its `{T}` taps and that pays all the same.
            // One that takes something needs it too where the count lacks mana, but a source that costs
            // mana could make enough: the count gives up nothing for that which both could use.
            told == mana::Told::Lacks && takes && feeds(pot, &t)
                || told != mana::Told::Lacks
                    && (takes || coupled && told == mana::Told::Open || ab.tap && beside(cx, slot))
        };
    worth
        && offered::activation(cx, seat, (slot, i))
            .unwrap_or_else(|| ask::activation(cx, seat, (slot, i)))
}

/// Whether `pot` has sources that cost mana, and all they add and what else it holds are as many units
/// as `total`.
fn feeds(pot: &Supply, total: &gx_prog::spell::Pips) -> bool {
    let c = &pot.coupled;
    if c.len == 0 {
        return false;
    }
    let each = c.words.iter().zip(&c.count).take(usize::from(c.len));
    let more = each.map(|(w, &n)| {
        let units = w
            .iter()
            .map(|&w| u32::from(gx_state::event::mana::count(w)));
        units.sum::<u32>() * u32::from(n)
    });
    pot.units() + more.sum::<u32>() >= total.iter().map(|&n| u32::from(n)).sum()
}

/// Whether the permanent in `slot` has a mana ability that neither taps it nor gives it up: the walk
/// leaves out all of a source whose own `{T}` the cost needs, and that ability can still pay (CR
/// 601.2g, 602.2b).
#[cold]
fn beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let bar = super::Bar::slot(Some(slot));
    super::mana_mask(cx, slot).is_ok_and(|want| beside_own(cx, &bar, slot, want) != 0)
}

/// [`pays_in`] of a mana ability begun with priority ([`fed::first`]): the pool or the other plain
/// sources pay ([`quick::quick`]). Where they do not tell, or the cost takes something they could
/// need ([`quick::lone`]), the payment judge does, asked where the potential has the mana
/// ([`question::pays_mana`]). In doubt it waits for its mana in the pool.
#[inline(never)]
fn pays_windowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    let t = costs::reduce::reduced_total(cx, seat, slot, ab)?;
    // A cost reduced to nothing needs no mana (CR 601.2f, 118.5).
    if t == [0; 8] {
        return Ok(true);
    }
    // A choice of colours is an ability for each (CR 106.1b), and all have one answer.
    let same = (ab.tap && ab.costs.is_empty()).then_some((slot, t, admit));
    let seen = af.seen.get_or_insert(quick::Seen::NONE);
    if let Some(ok) = seen.last(same) {
        return Ok(ok);
    }
    let known = if quick::lone(cx.env.derive.prog, ab) {
        let memo = af.plain.get_or_insert_with(super::plain::Memo::new);
        quick::quick(cx, (seat, slot), ab, (&t, admit), memo, seen)?
    } else {
        let pool = mana::plan(&mana::pool(cx.g, seat), &t, admit);
        pool.map(|_| true)
    };
    let ok = match known {
        Some(ok) => ok,
        None => {
            full(cx, seat, af)?;
            let pot = af.pot.as_ref();
            let some = |(pot, met): &(Supply, Met)| met.taps_again() || mana::pays(pot, &t, admit);
            (!af.exact || pot.is_some_and(some)) && question::pays_mana(cx, (seat, slot), ab)
        }
    };
    if let Some(seen) = &mut af.seen {
        seen.keep(same, ok);
    }
    Ok(ok)
}

/// Fills the listing's cached full potential where it has none.
#[inline]
fn full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    af: &mut Afford,
) -> Result<(), StepError> {
    if af.pot.is_none() {
        let plain = af.plain.get_or_insert_with(super::plain::Memo::new);
        let (pot, met) = af
            .pot
            .insert((Supply::of([0; gx_state::event::mana::CELLS]), Met::new()));
        af.exact = try_potential_met(cx, seat, pot, met, Some(plain))?;
    }
    Ok(())
}

#[inline(never)]
fn pays_non_zero<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> Result<bool, StepError> {
    // No restricted mana in the program: the mask is the constant 0.
    let admit = crate::control::admit::listing(cx, seat, slot, Some(ab))?;
    pays_with_admit(cx, seat, slot, ab, af, admit)
}

/// Whether the listing's cached full potential already rules `ab` out: a
/// non-mana ability with a non-zero mana cost, in a program with no
/// restricted mana, that the cached, exact potential cannot pay.
/// No potential is computed here: `false` when none is cached yet.
///
/// An ability whose total a reduction lowers (CR 601.2f, [`reduces_each`]) is
/// never ruled out here: the cached potential could not pay the unreduced
/// total and still pay the reduced one. Nor is one that permanents may be tapped
/// for ([`helped`]).
///
/// # Why it is exact
///
/// For an ability this accepts, [`super::try_ready_in`] returns `Ok(false)`
/// on every path without it, so the prefilter costs an ability nothing it
/// would have been listed for. Either one of the tests before [`pays`] is
/// false (they return `bool`, no error: `targets::ready` maps a candidate
/// error to "no candidate"), or [`pays`] runs, takes `admit = 0` (no
/// restricted mana, [`crate::control::admit::listing`]), finds that the
/// pool does not pay (the cached potential starts from the pool's cells and
/// only adds units, so a pool that paid would make the potential pay:
/// CR 601.2g, 605.3a; `exact` rules out a potential that dropped a unit),
/// and returns `false` at [`pays_with_admit`]'s test on the same cached
/// supply (unless a tap leg may choose otherwise, `Met::taps_again`, which
/// this leaves to that test). Within one listing nothing writes the store, so
/// the pool and the cache are what they were when it was filled. This test
/// computes nothing and has no error path, so no new capacity stall can
/// surface; an [`Afford::new`] (single tests) has no cache and behaves
/// exactly as before.
#[inline]
pub(super) fn ruled_out_cached<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> bool {
    ab.cost != [0; 8]
        && !ab.mana
        && !cx.env.restricted_mana
        && af.exact
        && !reduces_each(ab)
        && super::stages::helps(ab).is_none()
        && af.pot.as_mut().is_some_and(|(pot, met)| {
            !met.taps_again()
                && mana::lacks(pot, &ab.cost, 0)
                && !(ask::worth(met) && reach::within(cx, (pot, met, 0), &ab.cost))
                // As [`judged`] has it, so that no answer depends on which ability filled the cache.
                && !(feeds(pot, &ab.cost)
                    && ab.costs.iter().any(|l| question::mixed::takes(l.kind)))
        })
}

/// [`ruled_out_cached`] before a target search, filling the cache first from
/// the cells-only walk when it is empty (CR 602.2b, 601.2g): an ability the
/// seat's potential cannot pay skips its search.
///
/// # Why it is exact
///
/// It only ever fills `af.pot` with what [`pays_with_admit`] would put there,
/// and moves nothing else. It tries once per [`Afford`], for a non-mana
/// ability with a mana cost the pool does not pay, in a program with no
/// restricted mana, and none whose total a reduction lowers (those are the
/// abilities `pays_with_admit` would walk the potential for, with admit 0),
/// and only while `SbaCand`, with its closure `ce` and `chars`, is fresh:
/// then the walk's pulls do nothing (it pulls `TrigIndex` only in a program
/// with mana triggers, for which it returns at once). When
/// `potential_cells_only` answers `Ok(true)`, the program has no flexible
/// source and no mana trigger, and every source the walk met was free of cost
/// legs: [`try_potential_into`] then takes its non-flexible branch, meets the
/// same sources in the same order (nothing in a listing writes the store),
/// merges the same words into the same pool cells, never calls `source` or
/// `manatrig::bonus`, so it leaves `mana_approx` as it was and builds
/// `Supply::of(cells)` byte for byte; `exact` is [`is_exact`] with no count
/// moved, as it would be. Any other answer keeps nothing, and the listing goes
/// on as before. With the cache filled, [`ruled_out_cached`] is the test it
/// already is.
pub(super) fn ruled_out_first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ab: &Ability<'_>,
    af: &mut Afford,
) -> bool {
    if af.tried || af.pot.is_some() || ab.cost == [0; 8] || ab.mana {
        return false;
    }
    if cx.env.restricted_mana {
        af.tried = true;
        return false;
    }
    if reduces_each(ab)
        || mana::plan(&mana::pool(cx.g, seat), &ab.cost, 0).is_some()
        || !gx_view::derive::fresh_or_answered(&*cx.d, gx_view::derive::ViewId::SbaCand)
    {
        return false;
    }
    af.tried = true;
    let mut cells = [0u32; gx_state::event::mana::CELLS];
    if !matches!(
        super::potential_cells_only(cx, seat, &mut cells, af.plain.as_mut()),
        Ok(true)
    ) {
        return false;
    }
    let approx = cx.env.mana_approx;
    let mut met = Met::new();
    met.note_plain();
    let (pot, met) = af.pot.insert((Supply::of(cells), met));
    af.exact = is_exact(pot, approx, approx);
    met.left_out = Left::unless(af.exact);
    ruled_out_cached(cx, ab, af)
}

/// [`pays`] with the payment's restricted-mana `admit` mask given: a
/// cost-only frame (CR 116.2b, 118.12, 708.7) is no activated ability, so it
/// passes 0 and ability-only restrictions never admit a unit for it.
///
/// # Why the full potential rules an ability out first
///
/// Paying a total is an existence test over the supply — some assignment of
/// the seat's units to the cost's pips, never a particular one (CR 601.2g) —
/// and activating a mana ability only ever adds a unit (CR 605.3a), so
/// [`mana::pays`] is monotone in the supply: more units of a given kind, or a
/// unit that may pay more types (a flexible bucket's mask, a multi-unit
/// alternative, a unit `admit` lets through, CR 106.6), never turn a payable
/// cost unpayable. The full potential — every source the seat could activate,
/// nothing barred — is therefore the largest supply it has, and the potential
/// [`costs::lost`] then bars sources from is that same supply with units
/// taken away (CR 601.2h leaves the reserved `{T}` source out, CR 602.2b bars
/// the sources a chosen cost leg needs as candidates). A cost the full
/// potential cannot pay is thus not payable by the reduced one either, which
/// rules the ability out without paying `lost`'s per-source test and a second
/// potential walk.
///
/// The monotonicity is the matching's, so it holds for every unit kind: fixed
/// cells (per-type counts, or `mana::plan`'s matching when the cost has `{S}`
/// pips), flexible buckets and multi-unit alternatives (a matching whose nodes
/// are the supply's units, so a bucket with fewer units or a narrower mask can
/// only lose assignments), snow units (`{S}` pips take a unit with the snow
/// attribute) and restricted ones (`admit` masks a unit out of the matching; it
/// never adds one, CR 106.6). The one place the argument does not hold is a
/// potential the walk itself built short: past [`mana::FLEX`] flexible or
/// [`mana::MULTI`] alternative buckets, a bucket at its count limit, or a
/// thirteenth distinct mana key in the twelve pool cells, a source is recorded
/// narrower than it is (`env.mana_approx`), and a walk that skips a source can
/// then keep a unit the full one dropped. [`is_exact`] detects both, and the
/// prefilter is skipped for such a potential: the listing then answers exactly
/// as it did before.
pub(super) fn pays_with_admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    af: &mut Afford,
    admit: u128,
) -> Result<bool, StepError> {
    // The locked total's reduction (CR 601.2f, 118.7): counted here so the
    // pool test, the potential and the window all read one number, and only
    // for an ability that carries the reduction leg ([`reduces_each`]) — an
    // affordability test runs for every ability of every listing, so the
    // counting walk is never paid by the rest.
    let t = if reduces_each(ab) {
        costs::reduce::cost(cx, seat, slot, ab)
    } else {
        ab.cost
    };
    let cells = mana::pool(cx.g, seat);
    let own = if admit == 0 {
        mana::plan(&cells, &t, 0).is_some()
    } else {
        mana::plan(&cells, &t, admit).is_some()
    };
    if own {
        return Ok(true);
    }
    if ab.mana {
        return Ok(false);
    }
    // The largest supply the seat has: a cost it cannot pay no supply with
    // sources removed pays (see this function's docs).
    full(cx, seat, af)?;
    let Some((pot, met)) = af.pot.as_ref() else {
        return Ok(false);
    };
    // Unpaid by an exact `pot`: only a walk where a tap leg chooses otherwise
    // may pay (`potential::pays_for_taps`, CR 605.3a).
    af.told = af.exact.then(|| mana::told(pot, &t, admit));
    let unpaid = af.told.is_some_and(|told| told != mana::Told::Pays);
    if unpaid && !met.taps_again() {
        return Ok(false);
    }
    // A source its own `{T}` needs, or one a chosen cost leg needs as a
    // candidate (CR 601.2h, 602.2b), is left out of the potential.
    let lost = costs::lost_with(cx, seat, slot, ab, &mut af.barrable, af.plain.as_ref())?;
    let reserved = (ab.tap && (is_source(cx, seat, slot)? || met.took_slot(slot))).then_some(slot);
    let outer = costs::Outer::source(ab, slot);
    // The energy the ability's own cost takes is not there for a mana
    // ability to pay (CR 118.10, 107.14): its supply is walked without it.
    let energy = super::potential::spend(ab).1;
    let barred = (reserved, lost.as_ref(), outer, energy);
    // CR 602.2b, 601.2h: its own hand card, and those its cost takes, pay for
    // no mana.
    let hold = if met.looked_any() {
        held::for_ability(cx, seat, slot, ab)?.filter(|h| h.read_by(met))
    } else {
        None
    };
    if let Some(h) = hold {
        return held::keeping(cx, (slot, Some(h)), |cx| {
            pays_held(cx, (seat, slot, ab), (&t, admit), barred, met)
        });
    }
    let ok = (!unpaid
        && pays_less(
            cx,
            (seat, &t, admit),
            (pot, met, af.exact),
            barred,
            af.plain.as_mut(),
        )?)
        || ((met.taps_again() || outer.is_some())
            && super::potential::pays_for_taps(
                cx,
                (seat, [reserved, None], lost.as_ref(), outer),
                (0, energy),
                met,
                &mut |s| mana::pays(s, &t, admit),
            )?);
    // A permanent the cost leg takes is no mana for it too (CR 601.2h, 118.3):
    // asked only of a yes, and walked only where the mana could take a
    // candidate ([`kept::uncontested`]).
    let among = af.barrable.as_ref();
    match ok.then(|| costs::kept_leg(ab)).flatten() {
        Some(l) if !kept::uncontested(l, barred, (met, among)) => kept::pays(
            cx,
            (seat, slot, ab),
            (l, t.iter().map(|&p| usize::from(p)).sum()),
            barred,
            (met, among),
            &|s: &Supply| mana::pays(s, &t, admit),
        ),
        _ => spared::pays(cx, (seat, slot, ab), (&t, admit), (met, among), ok),
    }
}

/// [`pays_with_admit`]'s answer while `Env::hand_kept` keeps hand cards the full
/// walk looked at: the walk less `barred` that keeps them, asked with the
/// permanents a cost leg takes kept too ([`kept`]).
#[cold]
#[inline(never)]
fn pays_held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, ab): (u8, u16, &Ability<'_>),
    (t, admit): (&gx_prog::spell::Pips, u128),
    barred: kept::Barred<'_>,
    met: &Met,
) -> Result<bool, StepError> {
    let (reserved, lost, outer, energy) = barred;
    let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
    let without = ([reserved, None], lost, outer);
    try_potential_into_without_life(cx, seat, without, (0, energy), (&mut s, None, None))?;
    let ok = mana::pays(&s, t, admit)
        || (met.life_short
            && reserved.is_none()
            && lost.is_none()
            && super::potential::pays_for_life(cx, (seat, [None::<u16>, None]), t, admit)?)
        || ((met.taps_again() || outer.is_some())
            && super::potential::pays_for_taps(
                cx,
                (seat, [reserved, None], lost, outer),
                (0, energy),
                met,
                &mut |s| mana::pays(s, t, admit),
            )?);
    match ok.then(|| costs::kept_leg(ab)).flatten() {
        Some(l) => kept::pays(
            cx,
            (seat, slot, ab),
            (l, t.iter().map(|&p| usize::from(p)).sum()),
            barred,
            (met, None),
            &|s: &Supply| mana::pays(s, t, admit),
        ),
        _ => spared::pays(cx, (seat, slot, ab), (t, admit), (met, None), ok),
    }
}

/// [`pays_with_admit`]'s answer from the potential less what `barred` keeps out:
/// read off the full `pot` where that is exact, else walked.
#[inline]
fn pays_less<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, t, admit): (u8, &gx_prog::spell::Pips, u128),
    (pot, met, exact): (&Supply, &Met, bool),
    (reserved, lost, outer, energy): kept::Barred<'_>,
    plain: Option<&mut super::plain::Memo>,
) -> Result<bool, StepError> {
    // Engine point (CR 118.10): wrong, the walk sees the whole count.
    if energy > 0 && !gx_state::mutant::on("energy-ability-not-reserved") {
        let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
        try_potential_into_without_life(
            cx,
            seat,
            ([reserved, None], lost, outer),
            (0, energy),
            (&mut s, None, plain),
        )?;
        return Ok(mana::pays(&s, t, admit));
    }
    if reserved.is_some() || lost.is_some() {
        // Is there another supply without these sources? `known` tells from `pot`
        // where the walk less them is the same one, a built-short `pot` too.
        if let Some(ok) = less::known(cx, seat, (reserved, lost), (pot, met, exact), |s| {
            mana::pays(s, t, admit)
        })? {
            return Ok(ok);
        }
        let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
        less::walk_less(cx, seat, ([reserved, None], lost, outer), &mut s)?;
        return Ok(mana::pays(&s, t, admit));
    }
    // Nothing barred: an exact `pot` already answered above, a built-short one
    // answers now, or a walk for this payment when its life went to other mana.
    let short = met.life_short;
    Ok(exact
        || mana::pays(pot, t, admit)
        || (short && super::potential::pays_for_life(cx, (seat, [None::<u16>, None]), t, admit)?))
}

/// Whether `ab`'s mana total is lowered by the permanents its activator
/// controls (CR 601.2f, 118.7): the one test that decides whether a total is
/// `ab.cost` or the reduced one ([`costs::reduce::cost`]). The leg scan is
/// the whole cost; `ab.costs` is empty for most abilities.
fn reduces_each(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| matches!(l.kind, leg::REDUCE_EACH | leg::REDUCE_IF))
        || costs::reduce::is_boast(ab)
}

/// Whether a walk that started at `mana_approx` `before` and ended at `after`
/// wrote `pot` without dropping a unit: no declared limit is counted
/// (`after == before`), and not every one of the twelve pool cells holds a
/// distinct key, which is the only state in which `mana::merge` drops a
/// thirteenth.
fn is_exact(pot: &Supply, before: u32, after: u32) -> bool {
    after == before
        && pot
            .cells
            .iter()
            .any(|&c| gx_state::event::mana::count(c) == 0)
}

/// Whether the permanent in `slot` is one of `seat`'s mana sources (O(1)
/// lookup in `act_sets`, matching `walk::live_word`).
fn is_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    cx.pull(ViewId::SbaCand)?;
    let w = act_sets::walked(&cx.d.view(), usize::from(seat), true).word(usize::from(slot) / 32);
    if w & (1 << (slot % 32)) == 0 {
        return Ok(false);
    }
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    Ok(r.slots
        .get(usize::from(slot))
        .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0))
}
