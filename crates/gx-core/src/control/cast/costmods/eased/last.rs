//! `gx-core::control::cast::costmods::eased::last`: the last word of targets of a cast that a
//! permanent makes cheaper for a target it has: the choices after which the total cannot be paid
//! are not offered (CR 601.2c, 601.2f, 601.2h; #7217).
//!
//! - [`short`]: the targets that would leave the total more than can be paid.
//! - [`offer_done`]: the end of an "up to" word, where the total is then not too much.
//!
//! Each is a clear no of the payment judge ([`crate::judge`]); what it does not know is offered.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use gx_prog::spell::{Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::announce::{active_targets, mode_of};
use super::super::super::candidates::{listed, upto};
use super::super::super::modes::target_range;
use super::super::super::origin::target_match::{Records, records};
use super::super::super::target_pay::reduction;
use super::super::super::{FLAGS, SLOT_BASE, controller, flag, targets_of, total};
use super::super::Active;
use super::super::targeting::Hits;
use super::super::taxed::{self, Asker, Set};
use super::{Out, add};
use crate::control::activate::bits;
use crate::control::question::{self, Asked};
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::judge::Yield;
use crate::legal::Sink;

/// Whether the cast in `f` reads what its targets take off: not for new targets of a copy or a
/// changed target, which cost nothing (CR 115.7, 707.10c), and not beside a modifier that gives
/// the spell another way to pay.
fn asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    f: FrameRef,
) -> bool {
    active.eases()
        && active.by_target & taxed::GRANTS == 0
        && cx.read(usize::from(f.at) + FLAGS, 1) as u8 & flag::NEW_TARGETS == 0
        // Engine point (CR 601.2c, 601.2h, wrong): every legal target is offered.
        && !gx_state::mutant::on("target-reduction-choice-unread")
}

/// Where the places of the spell `o` end; `None` when more than one mode has some, or a word's
/// number of targets is chosen first.
fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, spell, specs): (ObjRef, &Spell<'_>, &[Target]),
) -> Option<usize> {
    let prog = cx.env.derive.prog;
    if prog.target_counts(spell.routine) != 0 || prog.run_word(spell.routine) != 0 {
        return None;
    }
    if spell.modes == 0 {
        return Some(specs.len());
    }
    let word = mode_of(cx.g, o);
    let (offsets, n) = (prog.mode_targets(spell.routine), spell.targets.len().min(8));
    (word.count_ones() == 1).then(|| target_range(offsets, n, word.trailing_zeros()).end)
}

/// Of the candidates of place `i` of the spell `o`, cast in frame `f`, those without enough taken
/// off the total to pay it, on a clear no of the payment judge (CR 601.2c, 601.2f, 601.2h).
/// `None` when a choice still to come could take something off, and when nothing would be left
/// beside the candidates in `taxed`: a decision always has an answer (CR 734.1). `done`: it lists
/// a way to choose no target.
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn short<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (f, o, spell): (FrameRef, ObjRef, &Spell<'_>),
    at: (&[Target], usize, bool),
    (taxed, done): (&Option<Set>, bool),
) -> Result<Option<Out>, StepError> {
    if !asks(cx, active, f) || end(cx, (o, spell, at.0)) != Some(at.1 + 1) {
        return Ok(None);
    }
    let (out, left) = refused(cx, active, (f, o, spell), at, taxed)?;
    Ok((left || done).then_some(out))
}

/// [`upto::offer_done`], but for a word that cannot end at place `i`: the total without another
/// target cannot be paid, and with one it may be (CR 601.2c, 601.2f, 601.2h).
#[inline]
pub(in crate::control::cast) fn offer_done<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    i: usize,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    if !upto::optional(upto::mask_of(cx, o.slot), i) {
        return Ok(true);
    }
    if cx.env.derive.prog.has_cost_mods() && unpaid_without(cx, f, (o, spell), i)? {
        return Ok(true);
    }
    upto::offer_done(cx, o.slot, i, sink)
}

/// Whether the word at the optional place `i` cannot end there.
#[cold]
#[inline(never)]
fn unpaid_without<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    i: usize,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let seat = controller(cx.g, o);
    let mut active = Active::NONE;
    // More modifiers than are kept is a stall counted where the total is set.
    if Active::collect(cx, seat, &mut active).is_err() || !asks(cx, &active, f) {
        return Ok(false);
    }
    let specs = active_targets(cx.g, spell, o);
    let last = end(cx, (o, spell, specs));
    let up_to = prog.up_to_targets(spell.routine);
    if last.is_none_or(|e| upto::word_end(up_to, i, e) != e) {
        return Ok(false);
    }
    let ask = asker(cx, f);
    let t = total::locked(cx, f, o, spell, &[0; 8])?;
    if !t.is_some_and(|t| ask.refuses(t.saturating_pips(), 0)) {
        return Ok(false);
    }
    let taxed = taxed::refused(cx, f, (o, spell), (specs, i, true), false)?;
    let (_, left) = refused(cx, &active, (f, o, spell), (specs, i, true), &taxed)?;
    Ok(left)
}

fn asker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Asker {
    Asker::new(question::window(cx, f, Yield::default()).map(Asked::partial))
}

/// The candidates of place `i` with which the total cannot be paid, and whether another is left
/// beside those in `taxed`.
fn refused<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (f, o, spell): (FrameRef, ObjRef, &Spell<'_>),
    (specs, i, lookahead): (&[Target], usize, bool),
    taxed: &Option<Set>,
) -> Result<(Out, bool), StepError> {
    let mut out = Out::NONE;
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok((out, true));
    };
    let seat = s.controller();
    let recs = records(cx.env.derive.prog, s.card, s.face);
    let mut all = Out::NONE;
    listed(cx, (specs, i), (o.slot, lookahead), (seat, 0), |c| {
        all.add(c);
        true
    })?;
    let chosen = targets_of(cx.g, o, i);
    let chosen = chosen.get(..i).unwrap_or(&[]);
    let before = active.target_hits(cx, o)?;
    let ask = asker(cx, f);
    let mut left = false;
    // The players and a target chosen before take nothing off; then the objects that may.
    let own = (i == 0).then_some(&recs);
    let mut last: Option<(Pips, bool)> = None;
    let players = (0..32u32).filter(|p| all.seats >> p & 1 != 0);
    for c in players.chain(bits(&all.objects).map(|s| SLOT_BASE + u32::from(s))) {
        let Some(less) = less_of(cx, active, c, (chosen, &before), (seat, own))? else {
            // One that adds a cost is asked about where that is.
            left |= !taxed::holds(taxed, c);
            continue;
        };
        let no = match last {
            Some((l, no)) if l == less => no,
            _ => {
                let t = total::locked_with(cx, f, o, spell, &less, (1, [0; 8]))?;
                let no = t.is_some_and(|t| ask.refuses(t.saturating_pips(), 0));
                last = Some((less, no));
                no
            }
        };
        if no {
            out.add(c);
        } else {
            left = true;
        }
    }
    Ok((out, left))
}

/// What the candidate `c` takes off the total beside the targets `chosen`, which give the hits
/// `before`: by the modifiers, and by the spell's own words `own`. `None` for one that adds.
fn less_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    c: u32,
    (chosen, before): (&[u32], &Hits),
    (seat, own): (u8, Option<&Records>),
) -> Result<Option<Pips>, StepError> {
    let mut less = [0; 8];
    let slot = c.checked_sub(SLOT_BASE).map(|s| s as u16);
    let of = slot.and_then(|s| Some((s, cx.g.regions().slots.get(usize::from(s))?.incarnation)));
    let Some((slot, incarnation)) = of else {
        return Ok(Some(less));
    };
    let v = ObjRef { slot, incarnation };
    if !chosen.contains(&v.to_u32()) {
        let (by, _) = active.added_by(cx, v, before)?;
        if by.more != [0; 8] {
            return Ok(None);
        }
        // A reduction of coloured mana alone (CR 118.7) is taken as any: the total is too low,
        // never too high.
        add(&mut less, &by.less);
        add(&mut less, &by.only);
    }
    if let Some(recs) = own {
        add(&mut less, &reduction(cx, seat, v.to_u32(), recs));
    }
    Ok(Some(less))
}
