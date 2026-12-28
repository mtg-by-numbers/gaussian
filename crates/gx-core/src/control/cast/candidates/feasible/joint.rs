//! Castability of a target spec that reads earlier targets of the same cast (CR 601.2c, 115.3).
//!
//! Targets are announced in order, so whether a candidate for spec `k` is legal
//! depends on what the earlier specs it names chose: "another target creature"
//! has a candidate only if some creature is distinct from some legal choice for
//! the first target. [`spec`] answers by searching those choices in ascending
//! order and stopping at the first assignment that leaves `k` a candidate: only
//! the specs `k` reads, directly or through another spec, are searched, and at
//! most [`MAX_TARGET_REFS`] earlier targets are readable, so the search is
//! bounded by the board and ends at once when the first pick works. A cast that
//! is already on the stack reads its choices from the stack object instead
//! ([`crate::filter_cx`]); this search is for the spell not yet cast, an
//! activated ability not yet activated and a trigger not yet put on the stack.
//!
//! [`listed`] keeps a choice from stranding a later target: a candidate for a
//! spec that a later "another target" reads is offered only if that later spec
//! still has a candidate once it is chosen (CR 601.2c: no dead end).

use gx_prog::filter::{Atom, Filter, MAX_TARGET_REFS, atom, cmp, needs};
use gx_prog::spell::{Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{candidates, candidates_with, first_candidate, upto};
use crate::control::{Ctx, GameStore, StepError, cast};
use crate::exec::SEAT_LIMIT;
use crate::legal::operand::OBJECT_BASE;

/// Whether `t` has a legal candidate.
pub(super) fn spec<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    t: &Target,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    match spell.targets.iter().position(|x| core::ptr::eq(x, t)) {
        Some(k) => feasible(
            cx,
            spell.targets,
            k,
            (slot, (seat, 0)),
            (0, &mut [0; MAX_TARGET_REFS]),
        ),
        None => Ok(first_candidate(cx, t, slot, (seat, 0))?.is_some()),
    }
}

/// Whether every spec of `specs` has a legal candidate (CR 601.2c, 602.2b,
/// 603.3d), for the targets of an ability or trigger not yet on the stack:
/// a spec that reads an earlier target is judged by [`feasible`].
pub(crate) fn all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, routine): (&[Target], u16),
    me: u16,
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    for k in 0..specs.len() {
        let found = has_candidate(cx, specs, k, (me, by_source))?;
        // CR 601.2c: an "up to" target may be left unchosen.
        if !found && !upto::optional(cx.env.derive.prog.up_to_targets(routine), k) {
            return Ok(false);
        }
    }
    if specs.len() > 1 {
        let up_to = cx.env.derive.prog.up_to_targets(routine);
        if upto::has_required_distinct(up_to) {
            return distinct_words(cx, specs, 0..specs.len().min(8), up_to, 0, me, by_source);
        }
    }
    Ok(true)
}

/// Whether the spell with its optional extra (a kick, CR 702.33g, or a promised gift, CR 702.174m), or
/// without it, whichever `extra` says, does not choose target `t`.
#[inline(always)]
pub(crate) fn not_with(t: &Target, extra: bool) -> bool {
    if extra {
        t.unkicked_only
    } else {
        t.kicked_only || t.gift_only
    }
}

/// Bitmask of inactive targets: `m`, and those only for a spell with its optional extra (a kick, CR
/// 702.33g, or a promised gift, CR 702.174m) or only for one without it, whichever `extra` is not.
pub(crate) fn inactive_mask(specs: &[Target], extra: bool, mut m: u8) -> u8 {
    if !specs
        .last()
        .is_some_and(|t| t.gift_only || t.kicked_only || t.unkicked_only)
    {
        return m;
    }
    for (i, t) in specs.iter().take(8).enumerate() {
        if not_with(t, extra) {
            m |= 1 << i;
        }
    }
    m
}

/// Whether spec `k` has a legal candidate for some choice of the earlier targets
/// it reads (CR 601.2c, 115.3).
#[inline]
pub(crate) fn has_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    k: usize,
    me_by: (u16, (u8, u32)),
) -> Result<bool, StepError> {
    let Some(t) = specs.get(k) else {
        return Ok(false);
    };
    if t.filter.needs & needs::TARGETS != 0 {
        feasible(cx, specs, k, me_by, (0, &mut [0; MAX_TARGET_REFS]))
    } else {
        Ok(first_candidate(cx, t, me_by.0, me_by.1)?.is_some())
    }
}

/// Whether every required continuation word in `specs[range]` (CR 115.3, 601.2c)
/// has pairwise-distinct legal targets.
#[cold]
#[inline(never)]
pub(crate) fn distinct_words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    range: core::ops::Range<usize>,
    up_to: u16,
    skip_mask: u8,
    me: u16,
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    words(cx, specs, range, (up_to, skip_mask, false), me, by_source)
}

/// [`distinct_words`] for the new targets of the copy in slot `me` (CR 707.10c, 115.7;
/// #6506): a word whose places share one spec needs no target for each place, as the
/// copy may keep any of its targets. A place whose target is gone may still take a spare
/// legal one, and `cast::resolving::list_keeping` keeps it from taking the last target a
/// later place could move to, so no place is posed with no answer. A word with a target
/// total (its listing reads the earlier places) is judged as a cast's is.
#[cold]
#[inline(never)]
pub(crate) fn copy_words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    range: core::ops::Range<usize>,
    (up_to, skip_mask): (u16, u8),
    me: u16,
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    // Engine point (CR 707.10c): a copy whose word has fewer legal targets than places
    // takes no new targets, though a place whose target is gone could take a spare one.
    let keeps = !gx_state::mutant::on("copy-places-need-every-target");
    words(cx, specs, range, (up_to, skip_mask, keeps), me, by_source)
}

/// [`distinct_words`]; `keeps`: the places are a copy's, which may keep their targets
/// ([`copy_words`]).
fn words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    range: core::ops::Range<usize>,
    (up_to, skip_mask, keeps): (u16, u8, bool),
    me: u16,
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    if gx_state::mutant::on("fixed-targets-castability-counts-repeats") {
        return Ok(true);
    }
    let end = range.end.min(specs.len()).min(8);
    let mut lo = range.start.min(end);
    while lo < end {
        let hi = upto::word_end(up_to, lo, end);
        let req: u8 = (lo..hi)
            .filter(|&k| skip_mask >> k & 1 == 0 && !upto::optional(up_to, k))
            .fold(0, |m, k| m | 1 << k);
        let need = req.count_ones() as usize;
        if need >= 2 {
            let first = req.trailing_zeros() as usize;
            let Some(first_spec) = specs.get(first) else {
                lo = hi;
                continue;
            };
            let uniform = first_spec.filter.needs & needs::TARGETS == 0
                && (lo..hi).all(|k| req >> k & 1 == 0 || specs.get(k) == Some(first_spec));
            if keeps
                && (cast::shared::word(specs, up_to, first).is_some()
                    || uniform && !super::super::total::has_cap(cx, me, first))
            {
                // A copy's place keeps its target when no other is left (CR 707.10c).
            } else if uniform {
                let mut count = 0usize;
                candidates(cx, first_spec, me, by_source, |_| {
                    count += 1;
                    count < need
                })?;
                if count < need {
                    return Ok(false);
                }
            } else if let Some(slice) = specs.get(..hi)
                // From the spell's first target: a filter names an earlier target by its
                // place in the spell, also where the word is a later mode's (CR 700.2c).
                && !distinct_from(
                    cx,
                    (slice, u16::from(!req)),
                    lo,
                    (me, by_source),
                    (&mut [u32::MAX; 8], &mut [0u32; MAX_TARGET_REFS]),
                )?
            {
                return Ok(false);
            }
        }
        lo = hi;
    }
    Ok(true)
}

/// The specs a filter's earlier-target atoms ([`Atom::earlier`], CR 115.3) name, as a bit set.
fn reads(f: &Filter) -> u8 {
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .filter_map(Atom::earlier)
        .fold(0, |m, i| m | 1 << (i & 7))
}

/// Whether spec `k` of `specs` has a candidate for some choice of the earlier
/// specs it reads (CR 601.2c): the first assignment found ends the search. The
/// specs before `fixed` are already chosen, in `chosen`.
fn feasible<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    k: usize,
    (me, by_source): (u16, (u8, u32)),
    (fixed, chosen): (usize, &mut [u32; MAX_TARGET_REFS]),
) -> Result<bool, StepError> {
    feasible_n(cx, specs, k, (me, by_source), (fixed, chosen), 1)
}

/// Whether spec `k` of `specs` has at least `need` distinct legal candidates for
/// some choice of the earlier specs it reads (CR 601.2c, 115.3).
fn feasible_n<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    k: usize,
    (me, by_source): (u16, (u8, u32)),
    (fixed, chosen): (usize, &mut [u32; MAX_TARGET_REFS]),
    need: usize,
) -> Result<bool, StepError> {
    if need == 0 {
        return Ok(true);
    }
    let (order, n) = order(specs, k, fixed);
    search_n(
        cx,
        specs,
        order.get(..n).unwrap_or(&[]),
        (me, by_source),
        chosen,
        need,
    )
}

/// The specs from `fixed` that spec `k` depends on, directly or through another spec (an
/// earlier spec's own reads), in announcement order, `k` (at most 7) last, and how many.
fn order(specs: &[Target], k: usize, fixed: usize) -> ([u8; 8], usize) {
    let k = k.min(7);
    let mut need = 1u8 << k;
    for j in (0..=k).rev() {
        if need >> j & 1 != 0
            && let Some(t) = specs.get(j)
        {
            need |= reads(&t.filter) & ((1u8 << j) - 1);
        }
    }
    let mut order = [0u8; 8];
    let mut n = 0;
    for j in (fixed..=k).filter(|&j| j == k || need >> j & 1 != 0) {
        if let Some(e) = order.get_mut(n) {
            *e = j as u8;
            n += 1;
        }
    }
    (order, n)
}

/// The most legal candidates spec `k` of `specs` has for any choice of the earlier specs it
/// reads, counted to `cap`, never the stack object `me` itself (CR 601.2b, 601.2c, 115.5): X
/// is announced, and a run word's run sized, before any target is chosen, so a word whose
/// filter reads an earlier target ("cards from target player's graveyard") is bounded by
/// the choice that leaves it the most. Run-word and X-word listings only.
#[cold]
#[inline(never)]
pub(crate) fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, k): (&[Target], usize),
    me_by: (u16, (u8, u32)),
    cap: usize,
) -> Result<usize, StepError> {
    let (order, n) = order(specs, k, 0);
    let earlier = order.get(..n.saturating_sub(1)).unwrap_or(&[]);
    let mut best = 0;
    tally(
        (specs, k),
        earlier,
        me_by,
        (&mut [0; MAX_TARGET_REFS], cap, &mut best),
        cx,
    )?;
    Ok(best)
}

/// [`most`] over each choice of the specs in `order`, the earlier choices in `chosen`.
fn tally<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    (specs, k): (&[Target], usize),
    order: &[u8],
    (me, by): (u16, (u8, u32)),
    (chosen, cap, best): (&mut [u32; MAX_TARGET_REFS], usize, &mut usize),
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let Some((&j, rest)) = order.split_first() else {
        let (Some(t), mut have) = (specs.get(k), 0usize) else {
            return Ok(());
        };
        candidates_with(cx, t, me, by, Some(chosen), |c| {
            have += usize::from(c != OBJECT_BASE + u32::from(me));
            have < cap
        })?;
        *best = (*best).max(have);
        return Ok(());
    };
    let Some(s) = specs.get(usize::from(j)) else {
        return Ok(());
    };
    let mut skip = 0;
    while *best < cap {
        let Some(c) = nth(cx, s, me, by, chosen, skip)? else {
            return Ok(());
        };
        if let Some(e) = chosen.get_mut(usize::from(j)) {
            *e = choice_of(cx, c);
        }
        tally(
            (specs, k),
            rest,
            (me, by),
            (&mut *chosen, cap, &mut *best),
            cx,
        )?;
        skip += 1;
    }
    Ok(())
}

/// Offers each legal candidate of spec `i` of `specs` to `each`, ascending, as
/// [`candidates`] does, except that a candidate which would leave a later
/// active spec reading it (or continuing its required word) without enough
/// legal targets is left out (CR 601.2b, 601.2c, 700.2c, 115.3).
pub(crate) fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    (me, lookahead): (u16, bool),
    by_source: (u8, u32),
    each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    if super::super::total::has_cap(cx, me, i) {
        return super::super::total::listed_capped(
            cx,
            (specs, i),
            (me, lookahead),
            by_source,
            each,
        );
    }
    listed_uncapped(cx, (specs, i), (me, lookahead), by_source, each)
}

/// [`listed`] without the `TargetTotal` filter (called directly when no total
/// constraint applies, or wrapped by [`super::super::total::listed_capped`]).
pub(crate) fn listed_uncapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    (me, lookahead): (u16, bool),
    by_source: (u8, u32),
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    // CR 115.3: a divided spell's targets are one instance of the word
    // "target", so an earlier one is not offered again.
    let taken = if i > 0 && lookahead && !gx_state::mutant::on("divided-targets-may-repeat") {
        divided_taken(cx, me, i.min(8))
    } else {
        None
    };
    if let Some(taken) = taken {
        return listed_inner(cx, (specs, i), (me, lookahead), by_source, |c| {
            repeats(c, taken.get(..i).unwrap_or(&[])) || each(c)
        });
    }
    // CR 601.2c: a later target of an "up to" word never repeats its word.
    // Target 0 continues no word.
    if i > 0
        && let Some((taken, lo)) = upto::taken(cx, me, i)
    {
        return listed_inner(cx, (specs, i), (me, lookahead), by_source, |c| {
            repeats(c, taken.get(lo..i).unwrap_or(&[])) || each(c)
        });
    }
    listed_inner(cx, (specs, i), (me, lookahead), by_source, each)
}

/// Whether candidate `c` names an object or seat already in `taken` (target
/// values as [`cast::targets_of`] writes them): CR 115.3.
fn repeats(c: u32, taken: &[u32]) -> bool {
    taken.iter().any(|&v| {
        v != u32::MAX
            && match c.checked_sub(OBJECT_BASE) {
                Some(slot) => v >= SEAT_LIMIT && v & 0xffff == slot,
                None => v == c,
            }
    })
}

/// Whether the specs of a divided spell not yet cast can all be given
/// different targets (CR 115.3, 601.2c): one instance of the word "target",
/// so a spell with fewer distinct legal targets than specs has no complete
/// choice and is not offered. Tries each spec's candidates in ascending order,
/// leaving out those an earlier spec took, and backs out when a later spec
/// has none.
pub(crate) fn distinct<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    up_to: u16,
    me: u16,
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    if gx_state::mutant::on("divided-castability-counts-repeats") {
        return Ok(true);
    }
    let mut taken = [u32::MAX; 8];
    let mut chosen = [0u32; MAX_TARGET_REFS];
    distinct_from(
        cx,
        (specs, up_to | u16::from(inactive_mask(specs, false, 0))),
        0,
        (me, by_source),
        (&mut taken, &mut chosen),
    )
}

fn distinct_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, up_to): (&[Target], u16),
    k: usize,
    (me, by_source): (u16, (u8, u32)),
    (taken, chosen): (&mut [u32; 8], &mut [u32; MAX_TARGET_REFS]),
) -> Result<bool, StepError> {
    let Some(t) = specs.get(k) else {
        return Ok(true);
    };
    if k >= 8 || upto::optional(up_to, k) {
        return distinct_from(cx, (specs, up_to), k + 1, (me, by_source), (taken, chosen));
    }
    let mut skip = 0usize;
    loop {
        let (mut seen, mut found) = (0usize, None);
        let before = taken.get(..k).unwrap_or(&[]);
        candidates_with(cx, t, me, by_source, Some(&*chosen), |c| {
            if repeats(c, before) {
                return true;
            }
            if seen == skip {
                found = Some(c);
                return false;
            }
            seen += 1;
            true
        })?;
        let Some(c) = found else {
            return Ok(false);
        };
        let obj = object_of(cx, c);
        if let Some(e) = taken.get_mut(k) {
            *e = if obj == 0 { c } else { obj };
        }
        if let Some(e) = chosen.get_mut(k) {
            *e = if obj == 0 { c } else { obj };
        }
        if distinct_from(cx, (specs, up_to), k + 1, (me, by_source), (taken, chosen))? {
            return Ok(true);
        }
        skip += 1;
    }
}

/// Whether answer `v` for target `i` of the divided spell `o` repeats one it
/// chose for an earlier target (CR 115.3, 601.2c): the answer is refused.
pub(crate) fn answer_repeats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    v: u32,
    i: u8,
) -> bool {
    if i == 0 {
        return false;
    }
    if upto::repeats(cx, o, v, usize::from(i)) {
        return true;
    }
    divided_taken(cx, o.slot, usize::from(i).min(8))
        .is_some_and(|t| t.iter().take(usize::from(i)).any(|&x| x == v))
}

/// [`answer_repeats`] for the target `i` of the copy `o` holds: kept (CR 707.10c), it
/// must not repeat one the copy has chosen since (CR 115.3, 115.7). It is compared as the
/// object it names, so a target that left (a new object, CR 400.7) never repeats the
/// object now in its slot.
pub(crate) fn code_repeats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    i: usize,
) -> bool {
    let Some(&v) = cast::targets_of(cx.g, o, i + 1).get(i) else {
        return false;
    };
    answer_repeats(cx, o, v, i as u8)
}

/// Whether the target place `i` of the copy `o` holds is one an earlier place `lo..i` of
/// its filter-form word ([`filter_word`]) now holds: kept, it would name one object twice
/// for the word (CR 115.3, 707.10c; #6522). Compared as stored values, so a target that
/// left (a new object, CR 400.7) never repeats the object now in its slot.
pub(crate) fn word_repeats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    (lo, i): (usize, usize),
) -> bool {
    let ts = cast::targets_of(cx.g, o, i + 1);
    ts.get(i).is_some_and(|v| {
        *v != crate::exec::UNCHOSEN && ts.get(lo..i).is_some_and(|w| w.contains(v))
    })
}

/// The places `lo..hi` of the word holding place `i` when it is lowered in the filter form
/// (CR 115.3; #6522): two or more places with no continuation bits, each later one "not the
/// earlier target" for every earlier place of the word, marked as its word's
/// ([`atom::WORD_PLACE`], not "another target"), all one spec once those are dropped, and no
/// place outside the word reading its targets. `None` for any other place.
pub(crate) fn filter_word(specs: &[Target], i: usize) -> Option<(usize, usize)> {
    // Engine point (CR 707.10c): "another target" is read as a later place of one word, so a
    // copy may not keep a target of it that the earlier target now names.
    let any = gx_state::mutant::on("copy-another-target-reads-as-word");
    let n = specs.len().min(8);
    let mut lo = 0;
    while lo < n {
        let (mut hi, mut word) = (lo + 1, 1u8 << lo);
        while (specs.get(hi).filter(|_| hi < n)).is_some_and(|t| excluded(t, !any) & word == word) {
            word |= 1 << hi;
            hi += 1;
        }
        if i >= hi {
            lo = hi;
            continue;
        }
        let first = base(specs.get(lo)?, 0);
        let same = first.filter.needs & needs::TARGETS == 0
            && (lo + 1..hi).all(|k| {
                let earlier = ((1u16 << k) - (1u16 << lo)) as u8;
                specs.get(k).is_some_and(|t| base(t, earlier) == first)
            });
        let outside = (specs.iter().enumerate())
            .any(|(k, t)| !(lo..hi).contains(&k) && reads(&t.filter) & word != 0);
        return (hi - lo >= 2 && same && !outside).then_some((lo, hi));
    }
    None
}

/// The places `t` excludes as "not that target" (CR 115.3): a bit for each `TARGET_REF`
/// atom compared `NE` that every clause of the filter runs, with `word` only those marked
/// [`atom::WORD_PLACE`].
pub(in crate::control::cast) fn excluded(t: &Target, word: bool) -> u8 {
    let f = &t.filter;
    let every = ((1u16 << f.n.min(8)) - 1) as u8;
    let marked = |a: &&Atom| !word || a.value & atom::WORD_PLACE != 0;
    (f.atoms.iter().take(usize::from(f.atoms_n)))
        .filter(|a| a.kind == atom::TARGET_REF && a.cmp == cmp::NE && a.clauses & every == every)
        .filter(marked)
        .filter_map(Atom::earlier)
        .fold(0, |m, i| m | 1 << (i & 7))
}

/// `t` without its "not target `j`" atoms for each `j` in `drop`, its needs recomputed.
fn base(t: &Target, drop: u8) -> Target {
    let mut b = *t;
    b.filter.atoms = Default::default();
    let mut n = 0usize;
    for a in t.filter.atoms.iter().take(usize::from(t.filter.atoms_n)) {
        let gone = a.kind == atom::TARGET_REF
            && a.cmp == cmp::NE
            && a.earlier().is_some_and(|i| drop >> (i & 7) & 1 != 0);
        if let Some(slot) = b.filter.atoms.get_mut(n).filter(|_| !gone) {
            *slot = *a;
            n += 1;
        }
    }
    b.filter.atoms_n = n as u8;
    b.filter = b.filter.with_needs();
    b
}

/// The first `n` targets the divided spell in slot `me` has chosen (`None`
/// for anything else: an ability, a spell that does not divide, a target `n` of another word
/// than the one it divides over).
#[inline(never)]
fn divided_taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    n: usize,
) -> Option<[u32; 8]> {
    let s = cx.g.regions().slots.get(usize::from(me)).copied()?;
    if zone::kind(s.zone, cx.layout_seats()) != zone::ZoneKind::Stack {
        return None;
    }
    let prog = cx.env.derive.prog;
    let sp = prog.spell(s.card, s.face)?;
    if sp.divide == 0 || sp.modes == 0 && n >= upto::divided_end(prog.up_to_targets(sp.routine)) {
        return None;
    }
    let o = ObjRef {
        slot: me,
        incarnation: s.incarnation,
    };
    Some(cast::targets_of(cx.g, o, n))
}

/// Precomputed look-ahead state for target `i` of a stack object.
struct Lookahead {
    active: cast::modes::Picked,
    dep: u8,
    up_to: u16,
    up_to_raw: u16,
    counts: u16,
    x: usize,
    word_hi: usize,
    word_skip: u16,
    same_word_req: bool,
    base_taken: [u32; 8],
}

/// The active target indices of stack object `me` (CR 700.2c): for a modal
/// spell or ability, only its chosen modes' targets; else all `n`.
fn active_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    me: u16,
    routine: Option<u16>,
) -> cast::modes::Picked {
    let all = cast::modes::Picked::all(n);
    let (Some(r), Some(s)) = (routine, cx.g.regions().slots.get(usize::from(me)).copied()) else {
        return all;
    };
    let (prog, o) = (
        cx.env.derive.prog,
        ObjRef {
            slot: me,
            incarnation: s.incarnation,
        },
    );
    if s.stack_source == 0 {
        return match prog.spell(s.card, s.face) {
            Some(sp) if sp.modes > 0 => {
                cast::modes::range_with(cx.g, prog, &sp, o, cx.env.has_casting)
            }
            _ => all,
        };
    }
    let offsets = prog.mode_targets(r);
    if offsets.is_empty() {
        return all;
    }
    cast::modes::Picked::of(cast::modes::pick::Ranges::new(
        offsets,
        n,
        cast::mode_of(cx.g, o),
    ))
}

/// The first place of the continuation word holding `k` under `up_to`.
fn word_start(up_to: u16, mut k: usize) -> usize {
    while k > 0 && upto::continues(up_to, k) {
        k -= 1;
    }
    k
}

/// Prepares look-ahead state for target `i` of `specs`, or `None` when no
/// active later target depends on `i`.
fn prepare_lookahead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    me: u16,
) -> Option<Lookahead> {
    let n = specs.len().min(8);
    let routine = upto::routine_of(cx, me);
    let up_to_raw = routine.map_or(0, |r| cx.env.derive.prog.up_to_targets(r));
    // CR 601.2c: a later "up to" target may be left unchosen, so it strands nobody.
    let up_to = if gx_state::mutant::on("optional-later-target-strands-first") {
        0
    } else {
        up_to_raw
    };
    let active = active_targets(cx, n, me, routine);
    let base = if i < MAX_TARGET_REFS { 1u8 << i } else { 0 };
    let dep = specs
        .iter()
        .enumerate()
        .take(n)
        .skip(i + 1)
        .fold(base, |d, (j, t)| {
            if d != 0 && active.has(j) && reads(&t.filter) & d != 0 {
                d | 1 << j
            } else {
                d
            }
        });
    let word_hi = upto::word_end(up_to_raw, i, n);
    let word_skip = (i + 1..word_hi)
        .filter(|&k| !active.has(k) || upto::optional(up_to, k))
        .fold(0u16, |m, k| m | 1 << k);
    // Uniform continuation words without target refs are symmetric (and copies
    // judge them in `resolving::place_must_keep`, CR 707.10c).
    let same_word_req = (i + 1..word_hi).any(|k| {
        word_skip >> k & 1 == 0
            && (specs.get(k) != specs.get(i)
                || specs
                    .get(k)
                    .is_some_and(|t| t.filter.needs & needs::TARGETS != 0))
    });
    if !same_word_req && dep == base {
        return None;
    }
    let counts = routine.map_or(0, |r| cx.env.derive.prog.target_counts(r));
    let seats = cx.layout_seats();
    let x = if counts >> 8 != 0 && !cast::count::done_early() {
        cx.g.regions()
            .slots
            .get(usize::from(me))
            .filter(|s| {
                zone::kind(s.zone, seats) == zone::ZoneKind::Stack
                    && (s.stack_source == 0
                        || s.cast_flags & gx_state::event::push_ability::ACTIVATED != 0)
            })
            .map_or(0, |s| usize::from(s.cast_x))
    } else {
        0
    };
    let mut base_taken = [u32::MAX; 8];
    if same_word_req && let Some((ts, lo)) = upto::taken(cx, me, i) {
        for (d, &v) in base_taken.iter_mut().zip(&ts).take(i).skip(lo) {
            *d = v;
        }
    }
    Some(Lookahead {
        active,
        dep,
        up_to,
        up_to_raw,
        counts,
        x,
        word_hi,
        word_skip,
        same_word_req,
        base_taken,
    })
}

/// Checks one later dependent target `j` (or its whole word when `j == lo`).
fn later_dep_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i, j): (&[Target], usize, usize),
    me_by: (u16, (u8, u32)),
    la: &Lookahead,
    (ch, checked): (&mut [u32; MAX_TARGET_REFS], &mut u8),
) -> Result<bool, StepError> {
    let lo = word_start(la.up_to_raw, j);
    if j > lo && (lo <= i || *checked >> lo & 1 != 0) {
        return Ok(true);
    }
    // CR 601.2b, 601.2c, 107.3a: an exact "X target ..." word requires X
    // distinct legal targets once X is announced.
    if la.counts >> (8 + j) & 1 != 0 && !cast::count::done_early() {
        *checked |= 1 << lo;
        return feasible_n(cx, specs, j, me_by, (i + 1, ch), la.x);
    }
    if upto::optional(la.up_to, j) {
        return Ok(true);
    }
    let end = upto::word_end(la.up_to_raw, j, specs.len().min(8));
    let req = (j..end)
        .filter(|&k| la.active.has(k) && !upto::optional(la.up_to, k))
        .count();
    let uniform = j == lo
        && req >= 2
        && (j + 1..end).all(|k| {
            !la.active.has(k) || upto::optional(la.up_to, k) || specs.get(k) == specs.get(j)
        });
    if uniform {
        *checked |= 1 << lo;
        return feasible_n(cx, specs, j, me_by, (i + 1, ch), req);
    }
    feasible(cx, specs, j, me_by, (i + 1, ch))
}

/// Whether choosing `val` at target `i` leaves every later active dependent
/// target (and any remaining required places of `i`'s word) completable.
fn later_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    me_by: (u16, (u8, u32)),
    la: &Lookahead,
    (chosen, val): (&[u32; MAX_TARGET_REFS], u32),
) -> Result<bool, StepError> {
    if la.same_word_req {
        let (mut t, mut ch) = (la.base_taken, *chosen);
        if let Some(e) = t.get_mut(i) {
            *e = val;
        }
        if let Some(slice) = specs.get(..la.word_hi)
            && !distinct_from(cx, (slice, la.word_skip), i + 1, me_by, (&mut t, &mut ch))?
        {
            return Ok(false);
        }
    }
    let (mut ch, mut checked) = (*chosen, 0u8);
    for j in i + 1..specs.len().min(8) {
        if la.dep >> j & 1 != 0
            && !later_dep_ok(cx, (specs, i, j), me_by, la, (&mut ch, &mut checked))?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// [`listed`] once the spec is known.
fn listed_inner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    (me, lookahead): (u16, bool),
    by_source: (u8, u32),
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    let Some(spec) = specs.get(i) else {
        return Ok(());
    };
    let n = specs.len().min(8);
    if !lookahead || i + 1 >= n {
        return candidates(cx, spec, me, by_source, each);
    }
    let Some(la) = prepare_lookahead(cx, (specs, i), me) else {
        return candidates(cx, spec, me, by_source, each);
    };
    let mut chosen = stack_chosen(cx, me);
    let mut skip = 0;
    while let Some(c) = nth(cx, spec, me, by_source, &chosen, skip)? {
        skip += 1;
        let val = choice_of(cx, c);
        if let Some(e) = chosen.get_mut(i) {
            *e = val;
        }
        let ok = later_ok(cx, (specs, i), (me, by_source), &la, (&chosen, val))?;
        if let Some(e) = chosen.get_mut(i) {
            *e = 0;
        }
        if ok && !each(c) {
            break;
        }
    }
    Ok(())
}

/// The targets the stack object in slot `me` has chosen so far (a seat for a
/// player, 0 for none or no stack object), as the filter context reads them.
fn stack_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
) -> [u32; MAX_TARGET_REFS] {
    let mut out = [0; MAX_TARGET_REFS];
    let Some(inc) =
        cx.g.regions()
            .slots
            .get(usize::from(me))
            .map(|s| s.incarnation)
    else {
        return out;
    };
    let o = ObjRef {
        slot: me,
        incarnation: inc,
    };
    for (to, v) in out
        .iter_mut()
        .zip(cast::targets_of(cx.g, o, MAX_TARGET_REFS))
    {
        // CR 115.1: a chosen player keeps its seat, for a later spec that reads it.
        if v != crate::exec::UNCHOSEN {
            *to = v;
        }
    }
    out
}

/// Chooses, for the spec at `order[0]`, each candidate in turn (under `chosen`),
/// and asks whether the specs after it can then be satisfied; the last spec
/// needs at least `need` distinct legal candidates.
fn search_n<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    order: &[u8],
    (me, by_source): (u16, (u8, u32)),
    chosen: &mut [u32; MAX_TARGET_REFS],
    need: usize,
) -> Result<bool, StepError> {
    let Some((&j, rest)) = order.split_first() else {
        return Ok(true);
    };
    let Some(t) = specs.get(usize::from(j)) else {
        return Ok(false);
    };
    if rest.is_empty() {
        if need <= 1 {
            return Ok(if t.filter.needs & needs::TARGETS == 0 {
                first_candidate(cx, t, me, by_source)?.is_some()
            } else {
                nth(cx, t, me, by_source, chosen, 0)?.is_some()
            });
        }
        let mut have = 0usize;
        candidates_with(cx, t, me, by_source, Some(chosen), |c| {
            have += usize::from(c != OBJECT_BASE + u32::from(me));
            have < need
        })?;
        return Ok(have >= need);
    }
    let mut skip = 0usize;
    // Every `skip` uses `nth`'s ascending-slot order so backtracking never skips
    // the lowest-slot candidate when `first_candidate` would start elsewhere in
    // the zone segment (CR 601.2c, 603.3d, 115.3).
    while let Some(c) = nth(cx, t, me, by_source, chosen, skip)? {
        if let Some(e) = chosen.get_mut(usize::from(j)) {
            *e = choice_of(cx, c);
        }
        if search_n(cx, specs, rest, (me, by_source), chosen, need)? {
            return Ok(true);
        }
        skip += 1;
    }
    Ok(false)
}

/// The `skip`th legal candidate of `t` (ascending) when the earlier targets are
/// `chosen`.
pub(crate) fn nth<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Target,
    me: u16,
    by_source: (u8, u32),
    chosen: &[u32; MAX_TARGET_REFS],
    skip: usize,
) -> Result<Option<u32>, StepError> {
    let (mut seen, mut found) = (0usize, None);
    candidates_with(cx, t, me, by_source, Some(chosen), |c| {
        if seen == skip {
            found = Some(c);
            return false;
        }
        seen += 1;
        true
    })?;
    Ok(found)
}

/// What a later spec reads of candidate `c` (CR 115.1, 115.3): the object's
/// reference, or the seat of a player.
fn choice_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: u32,
) -> u32 {
    match object_of(cx, c) {
        0 => c,
        obj => obj,
    }
}

/// The `ObjRef` a candidate code names, 0 for a player (the relation compares objects).
pub(crate) fn object_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    code: u32,
) -> u32 {
    let Some(slot) = code.checked_sub(OBJECT_BASE) else {
        return 0;
    };
    cx.g.regions().slots.get(slot as usize).map_or(0, |s| {
        ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
        .to_u32()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec_with(kind: u8, value: i16) -> Target {
        let mut t = Target::plain(0, 0, false);
        t.filter.atoms[0] = Atom {
            kind,
            cmp: cmp::EQ,
            value,
            clauses: 0xff,
        };
        t.filter.atoms_n = 1;
        t.filter = t.filter.with_needs();
        t
    }

    #[test]
    fn order_includes_earlier_target_for_blocking_target() {
        let specs = [
            Target::plain(0, 0, false),
            spec_with(atom::BLOCKING_TARGET, 0),
        ];
        let (ord, n) = order(&specs, 1, 0);
        assert_eq!((&ord[..n], n), (&[0u8, 1][..], 2));
    }

    #[test]
    fn order_includes_earlier_target_for_every_earlier_kind() {
        for r in atom::ROWS.iter().filter(|r| r.needs & needs::TARGETS != 0) {
            let specs = [Target::plain(0, 0, false), spec_with(r.kind, 0)];
            let (ord, n) = order(&specs, 1, 0);
            assert_eq!(
                (&ord[..n], n),
                (&[0u8, 1][..], 2),
                "earlier kind {} ({}) missed by joint::order",
                r.name,
                r.kind,
            );
        }
    }
}
