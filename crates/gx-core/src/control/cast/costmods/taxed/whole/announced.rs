//! `gx-core::control::cast::costmods::taxed::whole::announced`: what a cast announces before its
//! targets, without the choices after which no target it needs can be paid for (CR 601.2b, 601.2c,
//! 601.2f, 601.2h).
//!
//! A mode, X and the way a symbol is paid are chosen while the cost the targets add is not in the
//! total yet. Each choice offered is put to the search of the parent module, with the total stage
//! `TOTAL` would lock for it; one is left out on a clear no. What is still to be announced after
//! it is not in the total, which is then too low and never too high. When every choice is refused
//! all stay, and the cast is taken back as before: a decision always has an answer (CR 734.1).
//!
//! Cost: one flag while no permanent of the program changes a cost, and the cost modifiers read
//! once for a decision while none makes a target cost more. Nothing at a priority decision.
//!
//! Design: [05-cast-resolve.md](../../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use core::ops::{Range, RangeInclusive};

use gx_prog::casting::kick;
use gx_prog::spell::{FlexPip, GENERIC, Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::Program;

use super::super::super::super::announce::{kicks_of, mode_of};
use super::super::super::super::gift;
use super::super::super::super::modes::extra_of;
use super::super::super::super::modes::pick::{Picked, Ranges};
use super::super::super::super::origin::inactive_alt_mask_for;
use super::super::super::super::origin::target_match::records;
use super::super::super::super::{FLAGS, MAX_MODES, X_AT, flag, flex};
use super::super::super::Active;
use super::super::super::by_x::{ByX, XTop, tax_unread, with_x};
use super::super::Asker;
use super::{ASKS, Cast, Lost, Search, TRIES, feasible_x, joint, upto};
use crate::control::{Ctx, FrameRef, GameStore, StepError};

pub(in crate::control::cast) mod optional;

/// The cast in a frame, and what the choice asked about adds to the total it has so far.
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct Begun {
    pub f: FrameRef,
    pub o: ObjRef,
    pub more: Pips,
    pub life: u16,
    /// What is in that total and not owed: the symbols not announced yet.
    pub less: Pips,
    /// How many of those the choice asked about announces.
    pub told: usize,
}

/// What the choice asked about makes of the cast besides its cost (CR 702.33d, 702.174a).
#[derive(Clone, Copy)]
struct Then {
    kicked: bool,
    gift: bool,
}

impl Then {
    /// The cast as announced so far.
    const SAME: Self = Self {
        kicked: false,
        gift: false,
    };
}

/// The question of one decision: its cast, and the modifiers in play.
pub(super) struct Asking<'a> {
    pub(super) cast: Cast<'a>,
    pub(super) active: Active,
    at: Begun,
    pub(super) ask: Option<Asker>,
}

impl<'a> Asking<'a> {
    /// `None` when no permanent makes a target of `spell` cost more, or a choice still to come
    /// could take something off the cost.
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        o: ObjRef,
        spell: &'a Spell<'a>,
    ) -> Option<Self> {
        Self::then(cx, (f, o), spell, Then::SAME)
    }

    /// [`Self::of`] for the cast once `then` holds as well.
    fn then<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (f, o): (FrameRef, ObjRef),
        spell: &'a Spell<'a>,
        then: Then,
    ) -> Option<Self> {
        let prog = cx.env.derive.prog;
        if !prog.has_cost_mods() || spell.targets.is_empty() {
            return None;
        }
        let fl = cx.read(usize::from(f.at) + FLAGS, 1) as u8;
        let s = *cx.g.regions().slots.get(usize::from(o.slot))?;
        let mut active = Active::NONE;
        // More modifiers than are kept is a stall counted where the total is set.
        Active::collect(cx, s.controller(), &mut active).ok()?;
        // Engine point (CR 601.2b, wrong): what is announced is not asked about.
        if !active.taxes()
            || fl & flag::NEW_TARGETS != 0
            || gx_state::mutant::on("target-tax-announced-unread")
        {
            return None;
        }
        let up_to = prog.up_to_targets(spell.routine);
        let skip = if cx.env.has_casting {
            inactive_alt_mask_for(prog, s.card, s.face, fl & flag::ALT != 0)
        } else {
            0
        };
        let kicked = then.kicked || kick::total(kicks_of(cx.g, o)) != 0;
        let no_gift = !then.gift && !(spell.gift && gift::promised(cx.g, o));
        let skip = joint::inactive_mask(spell.targets, no_gift, kicked, skip);
        let empty = |i| upto::optional(up_to, i) || skip >> i & 1 != 0;
        let modes = spell.modes != 0 && prog.mode_pick(spell.routine).max > 1;
        if active.eases() && (modes || (0..spell.targets.len().min(8)).any(empty)) {
            return None;
        }
        let at = Begun {
            f,
            o,
            more: [0; 8],
            life: 0,
            less: flex::unannounced(cx, f, o),
            told: 0,
        };
        let cast = Cast {
            who: (s.controller(), o.slot, s.card, s.face),
            spell,
            flex: &[],
            base: [0; 8],
            mods: ([0; 8], [0; 8], [0; 8]),
            grants: 0,
            recs: records(prog, s.card, s.face),
            mode: None,
            up_to,
            skip,
            off: 0,
            known: 0,
            x: paid_x(cx, f, fl),
            counts: prog.target_counts(spell.routine),
            number: cx.read(usize::from(f.at) + X_AT, 2) as usize,
            exact: false,
            of: None,
            begun: Some(at),
            again: false,
        };
        // The life of the symbols announced is off the question's already.
        let ask = Asker::begun(cx, s.controller(), f);
        Some(Self {
            cast,
            active,
            at,
            ask: Some(ask),
        })
    }

    /// [`Self::of`] for a decision before X is announced: `None` too when a modifier reads the mana
    /// value that X raises (CR 202.3e), since the total may then be lower with a higher X.
    fn before_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        o: ObjRef,
        spell: &'a Spell<'a>,
    ) -> Option<Self> {
        Self::then_before_x(cx, (f, o), spell, Then::SAME)
    }

    fn then_before_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        of: (FrameRef, ObjRef),
        spell: &'a Spell<'a>,
        then: Then,
    ) -> Option<Self> {
        let q = Self::then(cx, of, spell, then)?;
        (spell.x == 0 || !q.active.by_value(cx.env.derive.prog)).then_some(q)
    }

    /// Whether no targets for the places `range` can be paid for once `more` and `life` are owed.
    fn refuses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        range: Range<usize>,
        (more, life): (Pips, u16),
    ) -> Result<bool, StepError> {
        self.cast.begun = Some(Begun {
            more,
            life,
            ..self.at
        });
        let mut ask = self.ask.take();
        // The last answer is for the choice before.
        if let Some(a) = &mut ask {
            a.last = None;
        }
        let mut s = Search {
            cast: &self.cast,
            active: &self.active,
            ask,
            from: 0,
            left: TRIES,
            asks: ASKS,
            lost: Lost::NONE,
        };
        let can = s.can(cx, range);
        self.ask = s.ask;
        Ok(!can?)
    }

    /// [`Self::refuses`] for the places `at` with X = `x` announced, which is in what is asked about:
    /// a target that needs it adds nothing. `exact`: with the targets legal at that X alone; else one
    /// that needs a higher X counts with what that adds.
    fn no_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: &Range<usize>,
        (x, exact): (u16, bool),
    ) -> Result<bool, StepError> {
        let spell = self.cast.spell;
        let mut more = [0; 8];
        let owed = u8::try_from(x.saturating_mul(u16::from(spell.x))).unwrap_or(u8::MAX);
        if let Some(g) = more.get_mut(GENERIC) {
            *g = owed;
        }
        self.cast.x = u8::try_from(x).unwrap_or(u8::MAX);
        self.cast.exact = exact;
        self.cast.number = usize::from(x);
        let x = self.cast.x;
        with_x(cx, spell, x, |cx| self.refuses(cx, at.clone(), (more, 0)))
    }

    /// The highest X in `among` that is not refused, or its first: a higher one only costs more, so
    /// each no holds for all above it.
    fn highest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: &Range<usize>,
        among: RangeInclusive<u16>,
    ) -> Result<u16, StepError> {
        let (lo, mut most) = among.into_inner();
        if self.cast.counts != 0 && lo < most {
            // Above the number of targets there are, each X is refused unasked.
            let ask = self.ask.replace(Asker::SILENT);
            most = self.search(cx, at, lo, most)?;
            self.ask = ask;
        }
        self.search(cx, at, lo, most)
    }

    /// [`Self::highest`] from `lo` to `most`: mostly the last can be paid for, and no other is asked
    /// about.
    fn search<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: &Range<usize>,
        mut lo: u16,
        mut most: u16,
    ) -> Result<u16, StepError> {
        if lo < most && !self.no_x(cx, at, (most, false))? {
            return Ok(most);
        }
        most = most.saturating_sub(u16::from(lo < most));
        while lo < most {
            let mid = lo + (most - lo).div_ceil(2);
            if self.no_x(cx, at, (mid, false))? {
                most = mid - 1;
            } else {
                lo = mid;
            }
        }
        Ok(lo)
    }

    /// The places of the modes chosen, without those between them of other modes; `None` before a
    /// mode is chosen.
    pub(super) fn places<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Option<Range<usize>> {
        let spell = self.cast.spell;
        if spell.modes == 0 {
            return Some(0..spell.targets.len().min(8));
        }
        let word = mode_of(cx.g, self.at.o);
        // Engine point (CR 700.2c, 601.2f, wrong): with more than one mode nothing is asked.
        let several =
            word.count_ones() > 1 && gx_state::mutant::on("target-tax-several-modes-unread");
        (word != 0 && !several).then(|| self.of_modes(cx.env.derive.prog, word))
    }

    /// Asks from now on about the modes `word`, together: their places.
    fn of_modes(&mut self, prog: &dyn Program, word: u32) -> Range<usize> {
        let spell = self.cast.spell;
        let n = spell.targets.len().min(8);
        let of = Picked::of(Ranges::new(prog.mode_targets(spell.routine), n, word));
        self.cast.off = (0..8).fold(0, |off, i| off | u8::from(!of.has(i)) << i);
        of.start()..of.end()
    }
}

/// The X the total of the cast in `f` has already (CR 107.3a), for which no target adds anything:
/// 0 until it is announced. A target that needs a higher X adds the rest. In a cast for an
/// alternative cost, or for free, no `{X}` of the mana cost is paid, whatever X is (CR 118.9).
fn paid_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    fl: u8,
) -> u8 {
    if fl & (flag::ALT | flag::FREE) != 0 {
        return u8::MAX;
    }
    // Engine point (CR 107.3a, wrong): the X a target needs is added to a total that has it.
    if gx_state::mutant::on("target-tax-announced-x-twice") {
        return 0;
    }
    u8::try_from(cx.read(usize::from(f.at) + X_AT, 2)).unwrap_or(u8::MAX)
}

/// Whether the choices of this decision are asked about at all: not while no permanent makes a
/// target of `spell` cost more, and the list is then made choice by choice as before.
pub(in crate::control::cast) fn asks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
) -> bool {
    Asking::before_x(cx, f, o, spell).is_some()
}

/// Of the modes `can`, a bit each, those to offer beside the modes `chosen` (CR 700.2a). `done`:
/// the choice may end instead.
#[inline(never)]
pub(in crate::control::cast) fn modes<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    (chosen, can): (u32, u32),
    done: bool,
) -> Result<u32, StepError> {
    let Some(mut q) = Asking::before_x(cx, f, o, spell) else {
        return Ok(can);
    };
    let prog = cx.env.derive.prog;
    let pick = prog.mode_pick(spell.routine);
    // What the modes chosen add is in the total (CR 700.2h, 702.120a).
    let had = extra_of(prog, spell.routine, pick, chosen);
    q.ask = q.ask.map(Asker::keeping);
    let mut left = can;
    for m in (0..MAX_MODES).filter(|m| can >> m & 1 != 0) {
        // Engine point (CR 700.2c, 601.2f, wrong): what the targets of the modes chosen add is left out.
        let beside = if gx_state::mutant::on("target-tax-each-mode-alone") {
            0
        } else {
            chosen
        };
        let at = q.of_modes(prog, beside | 1 << m);
        let mut more = extra_of(prog, spell.routine, pick, chosen | 1 << m);
        for (n, h) in more.iter_mut().zip(had) {
            *n = n.saturating_sub(h);
        }
        if !at.is_empty() && q.refuses(cx, at, (more, 0))? {
            left &= !(1 << m);
        }
    }
    Ok(if left == 0 && !done { can } else { left })
}

/// The highest X to offer, at most `hi` (CR 107.3a): a higher one only costs more, so each no
/// holds for all above it, and so does a word that needs X targets (CR 601.2c). Where a modifier reads the mana value that is not so, and `hi` stays.
#[inline(never)]
pub(in crate::control::cast) fn most_x<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    hi: u16,
) -> Result<u16, StepError> {
    // An alternative cost has an X of its own (CR 107.3a).
    let alt = cx.read(usize::from(f.at) + FLAGS, 1) as u8 & flag::ALT != 0;
    let numbers = cx.env.derive.prog.target_counts(spell.routine) >> 8 != 0;
    if alt || (spell.x == 0 && !numbers) || hi == 0 || x_untaxed() {
        return Ok(hi);
    }
    let Some(mut q) = Asking::before_x(cx, f, o, spell) else {
        return Ok(hi);
    };
    let Some(at) = q.places(cx) else {
        return Ok(hi);
    };
    let lo = q.highest(cx, &at, 0..=hi)?;
    Ok(if lo == 0 && q.no_x(cx, &at, (0, false))? {
        hi
    } else {
        lo
    })
}

/// Engine point (CR 601.2f, wrong): what a target adds is not asked about when X is announced.
fn x_untaxed() -> bool {
    gx_state::mutant::on("announced-judge-taxed-targets-unread")
}

/// Whether [`priced`] and [`most_x`] can tell what the targets of the cast add at an X, or none adds
/// anything (CR 601.2f).
pub(in crate::control::cast) fn told<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
) -> bool {
    if !cx.env.derive.prog.has_cost_mods() || spell.targets.is_empty() {
        return true;
    }
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return false;
    };
    let mut active = Active::NONE;
    let taxes = Active::collect(cx, s.controller(), &mut active).is_err() || active.taxes();
    // Where X says how many targets there are, [`most_x`] takes an X away on a clear no alone, and one
    // it does not know must not come in by what it costs without them (CR 601.2c, 601.2f).
    // Engine point (wrong): it is told there too.
    let prog = cx.env.derive.prog;
    let counts = (prog.target_counts(spell.routine) != 0 || prog.run_word(spell.routine) != 0)
        && !gx_state::mutant::on("announced-judge-x-of-targets-taken-as-told");
    let asked =
        |cx: &mut _| Asking::of(cx, f, o, spell).is_some_and(|mut q| q.places(cx).is_some());
    !taxes || x_untaxed() || !counts && asked(cx)
}

/// Of the X in `top` those to offer, where the price differs with X by more than X itself: each X
/// that has other targets, or another price, than the one before is asked about by itself, with the
/// targets legal at it (CR 202.3e, 601.2c, 601.2f). `top` when no X that may be announced is left.
pub(in crate::control::cast) fn priced<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    by: Option<&ByX>,
    top: XTop,
) -> Result<XTop, StepError> {
    if tax_unread() || x_untaxed() {
        return Ok(top);
    }
    let Some(by) = by else {
        return by_targets(cx, f, (o, spell), top);
    };
    let Some(mut q) = Asking::of(cx, f, o, spell) else {
        return Ok(top);
    };
    let Some(at) = q.places(cx) else {
        return Ok(top);
    };
    let (n, mut out) = (by.steady(), top);
    let moves = feasible_x::needs(cx, spell, o.slot, false);
    for x in by
        .allowed(top.most)
        .filter(|&x| (moves || x < n) && top.has(x))
    {
        if q.no_x(cx, &at, (x, true))? {
            out.short |= 1 << x;
        }
    }
    if n <= top.most && !moves {
        out.most = q.highest(cx, &at, n..=top.most)?;
        if out.most == n && q.no_x(cx, &at, (n, false))? {
            out.most = n.saturating_sub(1);
            out.short |= u64::from(n == 0);
        }
    }
    Ok(if by.some(&out) { out } else { top })
}

/// [`priced`] where X alone changes the price, and the filter of a target reads X: a higher X has
/// other targets, which can add less, so a no at one X says nothing of the next (CR 601.2c, 601.2f).
/// Every X asked about has a total of its own, and what the judge says of one mostly tells the others.
fn by_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    top: XTop,
) -> Result<XTop, StepError> {
    let prog = cx.env.derive.prog;
    // In a cast for an alternative cost, or for free, no `{X}` is paid (CR 118.9).
    let fl = cx.read(usize::from(f.at) + FLAGS, 1) as u8;
    let reads = spell.targets.iter().any(|t| t.filter.reads_x());
    // Engine point (CR 601.2c, 601.2f, wrong): no X is asked about with the targets it has.
    if !prog.has_cost_mods()
        || !reads
        || spell.x == 0
        || prog.target_counts(spell.routine) != 0
        || fl & (flag::ALT | flag::FREE) != 0
        || gx_state::mutant::on("target-tax-each-x-unread")
    {
        return Ok(top);
    }
    let Some(mut q) = Asking::before_x(cx, f, o, spell) else {
        return Ok(top);
    };
    let Some(at) = q.places(cx) else {
        return Ok(top);
    };
    let seat = q.cast.who.0;
    let legal = feasible_x::under(cx, spell, (o.slot, seat, 0), false)?;
    let mut can = legal;
    can &= !(!0u64).checked_shl(u32::from(top.most) + 1).unwrap_or(0);
    // The highest X that leaves what its targets add, and the one above it, tell most of the others.
    let most = 63 - can.leading_zeros().min(63) as u16;
    let ask = q.ask.replace(Asker::SILENT);
    q.no_x(cx, &at, (most, true))?;
    let adds = q.ask.as_ref().map_or(0, Asker::last_mana);
    q.ask = ask.map(Asker::keeping);
    let first = most.saturating_sub(adds.div_ceil(u16::from(spell.x)));
    let (all, mut out) = (can, top);
    for x in [first, first + 1].into_iter().chain((0..=most).rev()) {
        let bit = 1u64.checked_shl(u32::from(x)).unwrap_or(0);
        if can & bit != 0 {
            can &= !bit;
            if q.no_x(cx, &at, (x, true))? {
                out.short |= bit;
            }
        }
    }
    if all & !out.short != 0 || usize::from(top.most) >= 64 {
        return Ok(out);
    }
    above(cx, (&mut q, &at), legal & !all, (top, out))
}

/// How many X [`above`] asks about.
const ABOVE: usize = 8;

/// `out`, in which every X is refused, with the lowest X above them, one of `more`, that is not: the
/// spell was offered for it, and that no way to pay for it was found is no doubt that there is one.
/// `top` where that is refused too.
#[cold]
#[inline(never)]
fn above<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (q, at): (&mut Asking<'_>, &Range<usize>),
    more: u64,
    (top, out): (XTop, XTop),
) -> Result<XTop, StepError> {
    // Engine point (CR 601.2h, wrong): only an X that cannot be paid for is offered then.
    if gx_state::mutant::on("target-tax-x-above-unread") {
        return Ok(top);
    }
    let xs = (0..64u16).filter(|&x| more >> x & 1 != 0 && x > top.most);
    for x in xs.take(ABOVE) {
        if !q.no_x(cx, at, (x, true))? {
            return Ok(out.with(x));
        }
    }
    Ok(top)
}

/// Of the ways `can` to pay the symbol `pip`, a bit each, those to offer (CR 107.4e, 107.4f).
#[inline(never)]
pub(in crate::control::cast) fn ways<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    pip: FlexPip,
    can: u8,
) -> Result<u8, StepError> {
    if can.count_ones() < 2 {
        return Ok(can);
    }
    let Some(mut q) = Asking::of(cx, f, o, spell) else {
        return Ok(can);
    };
    let Some(at) = q.places(cx) else {
        return Ok(can);
    };
    q.at.told = 1;
    q.ask = q.ask.map(Asker::keeping);
    let mut left = can;
    for way in (0..pip.options()).filter(|w| can >> w & 1 != 0) {
        let (mut more, mut life) = ([0; 8], 0);
        pip.apply(way, &mut more, &mut life);
        if q.refuses(cx, at.clone(), (more, life))? {
            left &= !(1 << way);
        }
    }
    Ok(if left == 0 { can } else { left })
}
