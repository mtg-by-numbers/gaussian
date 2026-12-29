//! `gx-core::control::cast::costmods::eased`: a permanent that makes a spell cost less for a
//! target it has (`flag::TARGETING` without `flag::INCREASE`) before that target is chosen
//! (CR 601.2c, 601.2f, 601.2h; #7217).
//!
//! The total is locked after the targets are chosen, so a cast is legal when some choice of its
//! targets gives a total that can be paid. Until they are chosen the modifier has nothing to
//! read: whoever prices the cast earlier asks here what its targets could make of it.
//!
//! - [`pays`]: the listing's own payment test, asked again for each different way the targets
//!   can change the cost ([`Ways`]), the added costs of the same targets counted too.
//! - [`ahead`]: the most the targets still to be chosen can take off, for the choices a cast
//!   makes before them (a kicker, a mode, X, the way to pay a symbol).
//! - [`last`]: the choices at the last target decision after which the total cannot be paid.
//!
//! The walk over the targets leaves out what cannot do better than a way it has. It looks at most
//! at [`LOOKS`] objects and keeps at most [`WAYS`] ways; past either each place counts as if its
//! target took off all that an object it may hold could ([`Fits`]), so that nothing payable is
//! hidden. A word whose number of targets is chosen first is not read, as if it took nothing off.
//!
//! Cost: one bit of the collected modifiers, read only where the plain cost cannot be paid.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

pub(in crate::control::cast) mod last;

use core::ops::Range;

use gx_prog::filter::{self, Clause, Filter, MAX_CLAUSES, MAX_TARGET_REFS, needs, sig};
use gx_prog::spell::{Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::chars::casting_active;
use gx_view::derive::{Program, ViewId};

use super::super::announce::{extra, mode_of};
use super::super::candidates::feasible::{joint, x as feasible_x};
use super::super::candidates::{candidates_with, named_slots, upto};
use super::super::modes::{all_modes, target_range};
use super::super::origin::target_match::{Records, made, records};
use super::super::origin::{inactive_alt_mask_for, untargeted_reduction};
use super::super::{FLAGS, Listing, MAX_MODES, SLOT_BASE, flag, on_stack};
use super::by_x::{self, Allowed};
use super::targeting::{Gain, Hits, mana};
use super::taxed::Set;
use super::{Active, MAX_ACTIVE, PayOpt};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::exec::zone_code;

/// The most objects looked at in one walk, one more for each place.
const LOOKS: u32 = 1536;

/// The most different ways the targets change the cost that are kept.
const WAYS: usize = 8;

/// One way the targets change the cost: how often each modifier applies, which of the spell's own
/// reductions by its target hold (a bit each), and the X at which its targets are legal, a bit
/// each (CR 107.3a, 601.2c).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Way {
    hits: Hits,
    own: u8,
    x: u64,
}

impl Way {
    /// Whether `w` changes the cost alike, whatever the X its targets are legal at.
    fn like(&self, w: &Self) -> bool {
        self.hits == w.hits && self.own == w.own
    }
}

/// What an object at one place can count for: the modifiers, and the spell's own reductions by its
/// target, whose filter some object that the place takes can pass, a bit each.
#[derive(Clone, Copy, Default)]
struct Fits {
    rows: u16,
    own: u8,
}

/// The different ways found, each with every X at which some targets change the cost so.
struct Ways {
    found: [Option<Way>; WAYS],
    gains: [Gain; MAX_ACTIVE],
    /// Of the places the cast fills; empty for one it leaves out.
    fits: [Fits; 8],
}

impl Ways {
    /// Whether `f` takes as much off as `w` and adds no more, at each X of `w`.
    fn beats(&self, f: &Way, w: &Way) -> bool {
        let mut rows = self.gains.iter().zip(f.hits.iter().zip(&w.hits));
        w.x & !f.x == 0
            && w.own & !f.own == 0
            && rows.all(|(gain, (f, w))| if *gain == Gain::Adds { f <= w } else { f >= w })
    }

    /// Whether a way found [`Ways::beats`] `w`.
    fn beat(&self, w: &Way) -> bool {
        self.found.iter().flatten().any(|f| self.beats(f, w))
    }

    /// Notes `w`; false when there is no room for another.
    fn note(&mut self, mut w: Way) -> bool {
        if self.beat(&w) {
            return true;
        }
        if let Some(f) = self.found.iter().flatten().find(|f| f.like(&w)) {
            w.x |= f.x;
        }
        self.found = self.found.map(|f| f.filter(|f| !self.beats(&w, f)));
        let free = self.found.iter_mut().find(|f| f.is_none());
        free.map(|f| *f = Some(w)).is_some()
    }

    /// `way` with all that a target at each of the places `at` could take off.
    fn most(&self, mut way: Way, at: Range<usize>) -> Way {
        let open = self.fits.get(at).unwrap_or(&[]);
        for (i, (h, gain)) in way.hits.iter_mut().zip(self.gains).enumerate() {
            let n = open.iter().filter(|f| f.rows >> i & 1 != 0).count();
            *h = match gain {
                Gain::Once if n != 0 => 1,
                Gain::Each => h.saturating_add(n as u8),
                _ => *h,
            };
        }
        way.own |= open.iter().fold(0, |own, f| own | f.own);
        way
    }
}

/// Engine point (CR 601.2c, 601.2f, wrong): what a place can hold is not looked at, nor which earlier
/// target it reads.
fn any_place() -> bool {
    gx_state::mutant::on("target-reduction-by-any-place")
}

/// Whether some object that `t` takes could pass `f` (CR 601.2c, 601.2f), told by the zones of `t`
/// and by what a clause of each asks of the object itself; true in doubt.
fn could_pass(t: &Target, f: &Filter) -> bool {
    if any_place() {
        return true;
    }
    // Who controls and owns it is not compared: the two are asked from different seats.
    const SEATS: u128 = 0xffff << sig::CTL;
    let clauses = |f: &Filter| -> [Option<Clause>; MAX_CLAUSES] {
        let mut out = [None; MAX_CLAUSES];
        let some = f.clauses.iter().take(usize::from(f.n));
        out.iter_mut().zip(some).for_each(|(o, c)| *o = Some(*c));
        if f.n == 0 {
            out[0] = Some(Clause::default());
        }
        out
    };
    let agree = |a: &Clause, b: &Clause| a.mask & b.mask & !SEATS & (a.want ^ b.want) == 0;
    let (of_t, of_f) = (clauses(&t.filter), clauses(f));
    (0..7u32).filter(|z| t.zones >> z & 1 != 0).any(|z| {
        let here = Clause {
            mask: 0xff << sig::ZONE | 1 << (sig::STATUS + filter::status::PERMANENT),
            want: 1 << (sig::ZONE + z)
                | u128::from(z == u32::from(zone_code::BATTLEFIELD))
                    << (sig::STATUS + filter::status::PERMANENT),
            patch: 0,
        };
        let (a, b) = (of_t.iter().flatten(), of_f.iter().flatten());
        a.filter(|a| agree(a, &here))
            .any(|a| b.clone().any(|b| agree(b, &here) && agree(a, b)))
    })
}

/// Whether a filter reads the earlier target at place `k` (CR 115.3).
fn names(f: &Filter, k: usize) -> bool {
    let mut atoms = f.atoms.iter().take(usize::from(f.atoms_n));
    (any_place() && f.needs & needs::TARGETS != 0)
        || atoms.any(|a| a.earlier().is_some_and(|e| usize::from(e) == k))
}

/// The targets chosen so far: as a filter reads them, all of them, and what they change.
#[derive(Clone, Copy)]
struct Chosen {
    refs: [u32; MAX_TARGET_REFS],
    all: [u32; 8],
    way: Way,
}

impl Chosen {
    const NONE: Self = Self {
        refs: [0; MAX_TARGET_REFS],
        all: [u32::MAX; 8],
        way: Way {
            hits: [0; MAX_ACTIVE],
            own: 0,
            x: !0,
        },
    };

    fn with(mut self, k: usize, v: u32, way: Way) -> Self {
        if let Some(r) = self.refs.get_mut(k) {
            *r = v;
        }
        if let Some(r) = self.all.get_mut(k) {
            *r = v;
        }
        self.way = way;
        self
    }
}

/// How a cast is made: the places it does not fill (a bit each), the one mode asked about, and
/// whether it has every mode at once (CR 702.42a).
#[derive(Clone, Copy)]
struct Made {
    skip: u8,
    mode: Option<u32>,
    every: bool,
}

/// One walk over the targets a cast could take.
struct Walk<'a> {
    active: &'a Active,
    recs: Records,
    who: (u8, u16),
    spell: &'a Spell<'a>,
    up_to: u16,
    skip: u8,
    left: u32,
    ways: Ways,
}

/// The ways the targets of `spell`, cast by `seat` from `slot`, can change its cost, with the card on the stack when
/// that can change them (CR 601.2a, 601.2c, 601.2f).
fn ways<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    who: (u8, u16, u16, u8),
    spell: &Spell<'_>,
    made: Made,
) -> Result<Ways, StepError> {
    let (seat, slot, card, face) = who;
    let reads = active.reads(cx.env.derive.prog, (card, face));
    let there = on_stack::moves_price(cx, spell, reads, (slot, seat))?;
    on_stack::judged(cx, there, (slot, seat, face), |cx| {
        ways_now(cx, active, who, spell, made)
    })
}

/// [`ways`] of the board as it is.
fn ways_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (seat, slot, card, face): (u8, u16, u16, u8),
    spell: &Spell<'_>,
    made: Made,
) -> Result<Ways, StepError> {
    let prog = cx.env.derive.prog;
    let mut w = Walk {
        active,
        recs: records(prog, card, face),
        who: (seat, slot),
        spell,
        up_to: prog.up_to_targets(spell.routine),
        skip: made.skip,
        left: LOOKS,
        ways: Ways {
            found: [None; WAYS],
            gains: active.gains(prog),
            fits: [Fits::default(); 8],
        },
    };
    // The number of targets of such a word is not known yet (CR 601.2b, 601.2c).
    if prog.target_counts(spell.routine) != 0 || prog.run_word(spell.routine) != 0 {
        return Ok(w.ways);
    }
    let n = spell.targets.len().min(8);
    let offsets = prog.mode_targets(spell.routine);
    w.ways.fits = w.fits(prog);
    let mut whole = true;
    let modes = if made.every { 0 } else { spell.modes };
    if modes == 0 {
        whole = w.fill(cx, 0..n, Chosen::NONE)?;
    }
    for m in 0..u32::from(modes).min(MAX_MODES) {
        if whole && made.mode.is_none_or(|only| only == m) {
            whole = w.fill(cx, target_range(offsets, n, m), Chosen::NONE)?;
        }
    }
    if !whole {
        // Not all was looked at: nothing that some choice might pay is hidden.
        let only = made.mode.filter(|_| !made.every);
        let best = w.ways.most(
            Chosen::NONE.way,
            only.map_or(0..n, |m| target_range(offsets, n, m)),
        );
        w.ways.found = [None; WAYS];
        w.ways.note(best);
    }
    Ok(w.ways)
}

impl Walk<'_> {
    /// What each place the cast fills can count for.
    fn fits(&self, prog: &dyn Program) -> [Fits; 8] {
        let rows = self.active.targeting(prog);
        let mut out = [Fits::default(); 8];
        for (k, (out, t)) in out.iter_mut().zip(self.spell.targets).enumerate() {
            if self.skip >> k & 1 != 0 {
                continue;
            }
            for (i, m) in rows.iter().enumerate() {
                out.rows |= u16::from(m.is_some_and(|m| could_pass(t, &m.filter))) << i;
            }
            // The spell's own words read any of its targets (`origin::target_match`).
            for (i, rec) in self.recs.recs.iter().take(self.recs.n).enumerate() {
                out.own |= u8::from(could_pass(t, &rec.alt.filter)) << i;
            }
        }
        out
    }

    /// Notes the ways the places `at` can be filled after `so`, less those that are no better than
    /// one it has; false when it did not look at all of them.
    fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: Range<usize>,
        so: Chosen,
    ) -> Result<bool, StepError> {
        let Some(k) = at.clone().find(|&k| self.skip >> k & 1 == 0) else {
            return Ok(self.ways.note(so.way));
        };
        let Some(t) = self.spell.targets.get(k) else {
            return Ok(true);
        };
        // CR 115.6: left empty, with the rest of its word.
        if upto::optional(self.up_to, k)
            && !self.fill(cx, upto::word_end(self.up_to, k, at.end)..at.end, so)?
        {
            return Ok(false);
        }
        if self.ways.beat(&self.ways.most(so.way, k..at.end)) {
            return Ok(true);
        }
        let layout = cx.layout_seats();
        let named = named_slots(cx, t.zones, layout);
        let looks = 1 + named.iter().map(|w| w.count_ones()).sum::<u32>();
        let Some(left) = self.left.checked_sub(looks) else {
            return Ok(false);
        };
        self.left = left;
        let (objects, seats) = if t.filter.reads_x() && !t.players {
            (named, 0)
        } else {
            self.takes(cx, t, &so)?
        };
        let rest = k + 1..at.end;
        // Where no later place reads this one, one object of those that change the cost alike will do.
        let read = rest.clone().any(|j| self.reads(j, k));
        let mut met = Ways {
            found: [None; WAYS],
            ..self.ways
        };
        for slot in bits(&objects) {
            let Some(s) = cx.g.regions().slots.get(usize::from(slot)) else {
                continue;
            };
            let v = ObjRef {
                slot,
                incarnation: s.incarnation,
            };
            if slot == self.who.1 || self.word(&so, k).contains(&v.to_u32()) {
                continue;
            }
            let Some(way) = self.way(cx, t, v, &so)? else {
                continue;
            };
            let known = !read
                && met
                    .found
                    .iter()
                    .flatten()
                    .any(|f| f.like(&way) && way.x & !f.x == 0);
            if known || self.ways.beat(&self.ways.most(way, rest.clone())) {
                continue;
            }
            met.note(way);
            if !self.fill(cx, rest.clone(), so.with(k, v.to_u32(), way))? {
                return Ok(false);
            }
        }
        for p in (0..32).filter(|p| seats >> p & 1 != 0) {
            if !self.fill(cx, rest.clone(), so.with(k, p, so.way))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The objects and the players `t` takes after the targets `so`.
    fn takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: &Target,
        so: &Chosen,
    ) -> Result<(Set, u32), StepError> {
        let mut out = Out::NONE;
        candidates_with(cx, t, self.who.1, (self.who.0, 0), Some(&so.refs), |c| {
            out.add(c);
            true
        })?;
        Ok((out.objects, out.seats))
    }

    /// Whether it matters to the later place `j` which of the objects that change the cost alike is
    /// at place `k`. A place of the same word takes another object (CR 115.3); where it takes the
    /// same ones, as many of each kind are left whichever is taken.
    fn reads(&self, j: usize, k: usize) -> bool {
        let of = |i: usize| self.spell.targets.get(i);
        let (Some(late), Some(t)) = (of(j), of(k)) else {
            return false;
        };
        names(&late.filter, k) || (j < upto::word_end(self.up_to, k, 8) && late != t)
    }

    /// The targets before place `k` of the same word, which are other objects (CR 115.3).
    fn word<'s>(&self, so: &'s Chosen, k: usize) -> &'s [u32] {
        let mut lo = k;
        while lo > 0 && upto::continues(self.up_to, lo) {
            lo -= 1;
        }
        so.all.get(lo..k).unwrap_or(&[])
    }

    /// What the targets `so` change with `v` beside them; `None` when no X makes
    /// them legal together.
    fn way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: &Target,
        v: ObjRef,
        so: &Chosen,
    ) -> Result<Option<Way>, StepError> {
        let (seat, me) = self.who;
        let mut way = so.way;
        if t.filter.reads_x() {
            way.x &= feasible_x::at_which(cx, t, (me, seat, 0), v)?;
            if way.x == 0 {
                return Ok(None);
            }
        }
        // A target counts once, however often it is chosen (CR 601.2f).
        if !so.all.contains(&v.to_u32()) {
            (_, way.hits) = self.active.added_by(cx, v, &so.way.hits)?;
        }
        // The spell's own words read any of its targets (`origin::target_match`).
        way.own |= made(cx, seat, &[v.to_u32()], &self.recs);
        Ok(Some(way))
    }
}

/// Whether `seat` can pay for the cast `opt` of `spell` with some choice of its targets that
/// changes the cost (CR 601.2c, 601.2f, 601.2h), asked once the plain cost cannot be paid.
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn pays<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    (opt, card_casting): (PayOpt, bool),
) -> Result<bool, StepError> {
    if pays_branch(cx, memo, seat, at, spell, (opt, card_casting))? {
        return Ok(true);
    }
    // CR 601.2b, 702.174m: a gift costs nothing, and a target only for its promise may take more off.
    // Engine point (wrong): the listing does not look at such a target.
    if opt.branch != Branch::Printed
        || !(spell.gift && spell.targets.iter().any(|t| t.gift_only))
        || gx_state::mutant::on("promised-target-reduction-not-listed")
    {
        return Ok(false);
    }
    let opt = PayOpt {
        branch: Branch::Kicked,
        ..opt
    };
    pays_branch(cx, memo, seat, at, spell, (opt, card_casting))
}

/// [`pays`] with the targets of the branch in `opt` alone.
#[cold]
#[inline(never)]
fn pays_branch<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    (opt, card_casting): (PayOpt, bool),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (slot, card, face) = at;
    // Engine point (CR 601.2f, wrong): what a target takes off is not looked at in the listing.
    if opt.face_down.is_some()
        || spell.targets.is_empty()
        || gx_state::mutant::on("target-reduction-not-listed")
        // The cost of a mode is not in what is asked about, though its targets would be.
        || (spell.modes != 0 && opt.mode.is_none() && !prog.mode_costs(spell.routine).is_empty())
    {
        return Ok(false);
    }
    let Some(active) = memo.active.as_ref() else {
        return Ok(false);
    };
    let made = Made {
        skip: opt.branch.skips(cx, (card, face), spell),
        mode: opt.mode,
        every: false,
    };
    let ways = ways(cx, active, (seat, slot, card, face), spell, made)?;
    let recs = records(prog, card, face);
    let kicked = opt.branch == Branch::Kicked;
    let can = Allowed::of(cx, spell, (slot, seat), kicked)?;
    for w in ways.found.into_iter().flatten() {
        let can = can.at(w.x);
        if can.none() || w.hits == [0; MAX_ACTIVE] {
            continue;
        }
        let own = if recs.n == 0 || !card_casting {
            None
        } else {
            let mut own = untargeted_reduction(cx, seat, slot, (card, face))?;
            add(&mut own, &own_less(&recs, w.own));
            Some(own)
        };
        if let Some(a) = memo.active.as_mut() {
            a.hits = w.hits;
        }
        // CR 107.3a: the cost given pays for the least X; this target may need a higher one.
        let how = (opt, own, card_casting);
        let ok = by_x::at_each(cx, memo, seat, at, spell, how, &can);
        if let Some(a) = memo.active.as_mut() {
            a.hits = [0; MAX_ACTIVE];
        }
        if ok? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What some choice of targets makes of the price of a cast: how often each modifier applies, and
/// all that the spell's own words take off, if that is not what a listing reads.
pub(in crate::control) type Price = (Hits, Option<Pips>);

/// Each price that targets could give the printed cast of face `face` of the card in `slot`, the one
/// with no such target first (CR 601.2c, 601.2f); `None` where a price could be missing.
pub(in crate::control::cast) fn prices<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (seat, slot, card, face): (u8, u16, u16, u8),
) -> Option<[Option<Price>; WAYS + 1]> {
    let prog = cx.env.derive.prog;
    let mut out = [None; WAYS + 1];
    out[0] = Some(Price::default());
    let spell = prog.spell(card, face)?;
    // CR 202.3e: a higher X can cost less than the least one, and it is not chosen yet.
    // Engine point (wrong): the least X answers for all.
    if spell.x != 0 && active.by_value(prog) && !gx_state::mutant::on("listing-asks-at-the-least-x")
    {
        return None;
    }
    if !active.eases() || spell.targets.is_empty() {
        return Some(out);
    }
    // The X and the number of targets chosen first (CR 601.2b) could change the price too.
    // So could a promised gift, whose targets are not among these (CR 702.174m).
    if spell.x != 0
        || spell.gift
        || prog.target_counts(spell.routine) != 0
        || prog.run_word(spell.routine) != 0
    {
        return None;
    }
    let made = Made {
        skip: Branch::Printed.skips(cx, (card, face), &spell),
        mode: None,
        every: false,
    };
    let ways = ways(cx, active, (seat, slot, card, face), &spell, made).ok()?;
    let recs = records(prog, card, face);
    for (out, w) in out.iter_mut().skip(1).zip(ways.found.into_iter().flatten()) {
        let own = if recs.n == 0 {
            None
        } else {
            let mut own = untargeted_reduction(cx, seat, slot, (card, face)).ok()?;
            add(&mut own, &own_less(&recs, w.own));
            Some(own)
        };
        *out = Some((w.hits, own));
    }
    Some(out)
}

/// The way a listed cast is made, which says what places it fills (CR 118.9, 702.33g).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control::cast) enum Branch {
    Printed,
    Alternative,
    Kicked,
    /// Not told: only the places every way fills are read.
    Any,
}

impl Branch {
    /// The branch `mode` of a listing: `0` printed, `1` its alternative cost, `2` kicked.
    pub(in crate::control::cast) const fn of(mode: u8) -> Self {
        match mode {
            0 => Self::Printed,
            1 => Self::Alternative,
            _ => Self::Kicked,
        }
    }

    /// The places of `spell` a cast made so leaves out, a bit each.
    fn skips<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        self,
        cx: &Ctx<'_, '_, J, L, G, C>,
        (card, face): (u16, u8),
        spell: &Spell<'_>,
    ) -> u8 {
        let prog = cx.env.derive.prog;
        let of = |alt, kicked| {
            let skip = if cx.env.has_casting {
                inactive_alt_mask_for(prog, card, face, alt)
            } else {
                0
            };
            joint::inactive_mask(spell.targets, kicked, skip)
        };
        match self {
            Self::Printed => of(false, false),
            Self::Alternative => of(true, false),
            Self::Kicked => of(false, true),
            Self::Any => of(false, false) | of(true, false) | of(false, true),
        }
    }
}

/// What one choice of the targets still to come takes off the cost of a cast.
#[derive(Clone, Copy)]
pub(super) struct Taken {
    /// How often each modifier applies.
    pub hits: Hits,
    /// By the spell's own words.
    pub own: Pips,
}

/// The choices of targets that take something off, each with the X it is legal at and how much
/// mana it takes off.
pub(super) struct Ahead {
    found: [Option<(u64, i32, Taken)>; WAYS],
}

impl Ahead {
    /// The choice legal at X = `x` that takes the most off.
    pub(super) fn at(&self, x: u16) -> Taken {
        let mut most = Taken {
            hits: [0; MAX_ACTIVE],
            own: [0; 8],
        };
        let mut best = 0;
        // Engine point (CR 601.2c, wrong): a target counts at an X at which it is not legal.
        let any = gx_state::mutant::on("target-reduction-at-any-x");
        for (legal, off, taken) in self.found.iter().flatten() {
            if (any || legal >> x.min(63) & 1 != 0) && *off > best {
                (best, most) = (*off, *taken);
            }
        }
        most
    }

    /// The least X from which each choice stays legal, or stays not, to X = 63.
    pub(super) fn steady(&self) -> u8 {
        let ends = self.found.iter().flatten().map(|(legal, ..)| {
            64 - if legal >> 63 != 0 {
                legal.leading_ones()
            } else {
                legal.leading_zeros()
            }
        });
        ends.max().unwrap_or(0).min(63) as u8
    }
}

/// What the targets of the spell `o`, cast in frame `f`, can take off its cost (CR 601.2b, 601.2c,
/// 601.2f): by the modifiers in play, and by the spell's own words. What those targets add counts
/// against it, and nothing is taken off where they add as much. `None` when no target can take
/// something off. `kicked`: as if a kicker were paid.
#[inline]
pub(super) fn ahead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (FrameRef, ObjRef),
    spell: &Spell<'_>,
    kicked: bool,
) -> Result<Option<Ahead>, StepError> {
    if spell.targets.is_empty() || !(cx.env.has_casting || cx.env.has_cost_mods) {
        return Ok(None);
    }
    let Some(s) = cx.g.regions().slots.get(usize::from(at.1.slot)).copied() else {
        return Ok(None);
    };
    let own = cx.env.has_casting
        && s.status & status::FACE_DOWN == 0
        && records(cx.env.derive.prog, s.card, s.face).n != 0;
    let mut active = Active::NONE;
    if cx.env.has_cost_mods {
        Active::collect(cx, s.controller(), &mut active)?;
    }
    // Engine point (CR 601.2b, 601.2f, wrong): a choice before the targets does not count them.
    if !(own || active.eases()) || gx_state::mutant::on("target-reduction-not-announced") {
        return Ok(None);
    }
    ahead_slow(cx, &active, at, spell, (own, kicked)).map(Some)
}

/// [`ahead`] where a target can take something off. `own`: the spell's own words are read.
#[cold]
#[inline(never)]
fn ahead_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (f, o): (FrameRef, ObjRef),
    spell: &Spell<'_>,
    (own, asked): (bool, bool),
) -> Result<Ahead, StepError> {
    let mut out = Ahead {
        found: [None; WAYS],
    };
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok(out);
    };
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
    let alt = cx.read(usize::from(f.at) + FLAGS, 1) as u8 & flag::ALT != 0;
    // Engine point (CR 702.33g, wrong): the targets that the kicker asked about adds are not read.
    let kicked =
        asked && !gx_state::mutant::on("kicked-target-reduction-unread") || extra(cx.g, spell, o);
    let branch = match (alt, kicked) {
        (true, _) => Branch::Alternative,
        (_, true) => Branch::Kicked,
        _ => Branch::Printed,
    };
    let word = mode_of(cx.g, o);
    // CR 702.42a: the entwine cost asked about pays for every mode.
    let entwine = asked && casting_active(prog, s.card, s.face).any(|c| c.entwine());
    let made = Made {
        skip: branch.skips(cx, (s.card, s.face), spell),
        mode: (word.count_ones() == 1).then(|| word.trailing_zeros()),
        every: word == all_modes(spell) || entwine,
    };
    let who = (s.controller(), o.slot, s.card, s.face);
    let ways = ways(cx, active, who, spell, made)?;
    let recs = records(prog, s.card, s.face);
    let takes = active.takes_off(prog);
    for (w, out) in ways.found.into_iter().flatten().zip(&mut out.found) {
        let hits = w.hits.iter().zip(takes);
        let off: i32 = hits.map(|(h, off)| i32::from(*h) * off).sum();
        let by = if own { own_less(&recs, w.own) } else { [0; 8] };
        let taken = Taken {
            hits: w.hits,
            own: by,
        };
        *out = Some((w.x, off + mana(&by), taken));
    }
    Ok(out)
}

/// What the reductions `hold` (a bit each) of a spell's own take off (CR 601.2f).
pub(in crate::control::cast) fn own_less(recs: &Records, hold: u8) -> Pips {
    let mut own = [0; 8];
    for (i, rec) in recs.recs.iter().take(recs.n).enumerate() {
        if hold >> i & 1 != 0 {
            add(&mut own, &rec.pips);
        }
    }
    own
}

/// Candidates of a target decision: the slots of the objects, and the players, a bit each.
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct Out {
    objects: Set,
    seats: u32,
}

impl Out {
    pub(in crate::control::cast) const NONE: Self = Self {
        objects: [0; SLOT_WORDS],
        seats: 0,
    };

    /// Each candidate, the players first.
    pub(in crate::control::cast) fn each(&self) -> impl Iterator<Item = u32> + use<'_> {
        let players = (0..32u32).filter(|p| self.seats >> p & 1 != 0);
        players.chain(bits(&self.objects).map(|s| SLOT_BASE + u32::from(s)))
    }

    pub(in crate::control::cast) fn add(&mut self, c: u32) {
        match c.checked_sub(SLOT_BASE) {
            None => self.seats |= 1 << (c & 31),
            Some(s) => {
                if let Some(w) = self.objects.get_mut(s as usize / 32) {
                    *w |= 1 << (s % 32);
                }
            }
        }
    }

    /// Whether the candidate `c` is in it.
    pub(in crate::control::cast) fn has(&self, c: u32) -> bool {
        match c.checked_sub(SLOT_BASE) {
            None => self.seats >> (c & 31) & 1 != 0,
            Some(s) => {
                let w = self.objects.get(s as usize / 32);
                w.is_some_and(|w| w >> (s % 32) & 1 != 0)
            }
        }
    }
}

/// Adds `b` to `a`, symbol by symbol.
fn add(a: &mut Pips, b: &Pips) {
    a.iter_mut()
        .zip(b)
        .for_each(|(a, b)| *a = a.saturating_add(*b));
}

/// The modifiers that count for a spell of `seat`, when one can make it cost less for a target.
pub(in crate::control::cast) fn easing<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Option<Active>, StepError> {
    if !cx.env.derive.prog.has_cost_mods() {
        return Ok(None);
    }
    let mut active = Active::NONE;
    Active::collect(cx, seat, &mut active)?;
    Ok(active.eases().then_some(active))
}

/// Adds to `less` what the target `v` (0 for a player) takes off the cost of a spell with no
/// target yet, by the modifiers in `active` (CR 601.2f).
pub(in crate::control::cast) fn less_by<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: Option<&Active>,
    v: u32,
    less: &mut Pips,
) -> Result<(), StepError> {
    if let Some(active) = active.filter(|_| v != 0) {
        let (by, _) = active.added_by(cx, ObjRef::from_u32(v), &[0; MAX_ACTIVE])?;
        add(less, &by.less);
        add(less, &by.only);
    }
    Ok(())
}
