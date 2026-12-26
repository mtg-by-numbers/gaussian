//! `gx-core::control::cast::costmods::taxed::whole::together`: the targets of one place after which
//! no choice for the places still to come can be paid for with it (CR 601.2c, 601.2f, 601.2h).
//!
//! Each target can be payable by itself and still not with any that a later word needs. At a target
//! decision with such places to come, the search of the parent module fills them behind each kind of
//! candidate. One budget serves the whole decision: where it ends, a candidate stays.
//!
//! Not told: a word whose number of targets X sets, and a later place that reads X.
//!
//! Cost: nothing while no permanent makes a target cost more ([`Asking::of`]), and nothing at the
//! last place a cast must fill.
//!
//! Design: [05-cast-resolve.md](../../../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use gx_prog::spell::Spell;
use gx_state::event::stack_word::UNCHOSEN;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::super::targets_run;
use super::super::{Asker, Set};
use super::announced::Asking;
use super::{ASKS, Alike, Chosen, KINDS, Lost, Met, Search, TRIES, takes};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::{Ctx, FrameRef, GameStore, StepError};

impl Chosen {
    /// The targets `ts` that the cast has, by place, and the places they are at, a bit each. What they
    /// add is in the total already.
    fn begun(ts: &[u32]) -> (Self, u8) {
        let (mut so, mut known) = (Self::NONE, 0);
        for (k, &t) in ts
            .iter()
            .enumerate()
            .take(8)
            .filter(|(_, t)| **t != UNCHOSEN)
        {
            known |= 1 << k;
            if let Some(r) = so.refs.get_mut(k) {
                *r = t;
            }
            if let Some(r) = so.all.get_mut(k) {
                *r = t;
            }
        }
        (so, known)
    }
}

/// Of the `objects` that place `i` of the spell `o`, cast in frame `f`, can take, those with which no
/// choice for the later places can be paid for.
#[inline(never)]
pub(in crate::control::cast::costmods::taxed) fn refused<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    (i, objects): (usize, &Set),
) -> Result<Set, StepError> {
    let none = [0; SLOT_WORDS];
    let prog = cx.env.derive.prog;
    let n = spell.targets.len().min(8);
    // Engine point (CR 601.2c, 601.2f, wrong): each target is asked about by itself.
    if i + 1 >= n
        || prog.target_counts(spell.routine) != 0
        || prog.run_word(spell.routine) != 0
        || gx_state::mutant::on("target-tax-later-word-unread")
    {
        return Ok(none);
    }
    let Some(mut q) = Asking::of(cx, f, o, spell) else {
        return Ok(none);
    };
    let Some(at) = q.places(cx) else {
        return Ok(none);
    };
    let Some(t) = spell.targets.get(i) else {
        return Ok(none);
    };
    let rest = i + 1..at.end;
    let to_come = |k: &usize| q.cast.fills(*k);
    let mut later = (rest.clone().filter(to_come)).filter_map(|k| spell.targets.get(k));
    // What is taken off the cost by a target to come is not told, and neither is one that reads X.
    if rest.clone().filter(to_come).count() == 0
        || t.filter.reads_x()
        || later.any(|t| t.filter.reads_x())
        || q.active.eases()
        || q.cast.recs.n != 0
    {
        return Ok(none);
    }
    let (ts, m) = targets_run(cx.g, o);
    let (mut so, known) = Chosen::begun(ts.get(..i.min(m)).unwrap_or(&[]));
    so.hits = q.active.target_hits(cx, o)?;
    q.cast.known = known | 1 << i;
    let mut s = Search {
        cast: &q.cast,
        active: &q.active,
        ask: q.ask.take().map(Asker::keeping),
        from: 0,
        left: TRIES,
        asks: ASKS,
        lost: Lost::NONE,
    };
    let after = s.later(cx, rest.clone())?;
    let (mut no, mut can) = (Met([None; KINDS]), Met([None; KINDS]));
    let mut out = none;
    for slot in bits(objects) {
        let Some(inc) = (cx.g.regions().slots.get(usize::from(slot))).map(|s| s.incarnation) else {
            continue;
        };
        let v = ObjRef {
            slot,
            incarnation: inc,
        };
        let Some(adds) = s.kind(cx, t, v, &so)? else {
            continue;
        };
        // An object that is a target already is like no other.
        let told = !so.all.contains(&v.to_u32());
        let alike: Option<Alike> =
            (after.as_ref().filter(|_| told)).map(|l| (adds, takes(l, slot)));
        if can.has(alike) {
            continue;
        }
        if !no.has(alike) {
            if s.fill(cx, rest.clone(), so.with(i, v.to_u32(), &adds))? {
                can.note(alike);
                continue;
            }
            no.note(alike);
        }
        if let Some(w) = out.get_mut(usize::from(slot) / 32) {
            *w |= 1 << (slot % 32);
        }
    }
    Ok(out)
}
