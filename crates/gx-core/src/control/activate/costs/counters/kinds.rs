//! `gx-core::control::activate::costs::counters::kinds`: which counters go, where a cost names no kind and
//! takes one or two from its source, or one from a permanent its payer picks (CR 601.2h, 602.2b, 118.3, 122.1).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md).
//!
//! The question is the one a resolving ability asks (`control::choose::counter_kind`), once for each
//! counter; a kind with none left is not among the answers. One kind there is taken unasked, and the
//! caller asks nothing where all go. The kinds said so far stand in the frame's `KINDS_AT` word, a
//! byte each, and the slot of a permanent picked in `PICKS_AT`, so that the counters go together once the last is said: two of one kind as one event.
//!
//! Cost: cold; runs only for such a cost.

use gx_prog::filter::atom::ANY_COUNTER;
use gx_prog::part::{Does, Takes};
use gx_prog::spell::Leg;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::sba_cand::counter;

use super::super::super::super::choose::{self, kind, option};
use super::super::super::super::{Ctx, FrameRef, GameStore, StepError};
use super::super::{KINDS_AT, OBJ, PICKS_AT, SEAT};
use super::cant;

/// How many kinds the word holds: the most counters of no named kind a compiled cost takes.
pub(in crate::control) const MOST: u8 = 2;

/// In place of the register a resolving ability names, the source of the activation.
pub(in crate::control) const OF_COST: u8 = u8::MAX;

/// The same, the permanent picked for the part being paid.
pub(in crate::control) const OF_PICK: u8 = OF_COST - 1;

/// Whether part `l` takes a counter of no named kind off a permanent its payer picks.
pub(in super::super) fn unnamed(l: &Leg) -> bool {
    let p = l.part();
    p.does == Does::Take && p.takes == Takes::Pick && super::amount_kind(l.n).1 == ANY_COUNTER
}

/// Starts such a part: no kind is said yet, and `slot` is the permanent picked, if one is. An earlier part may
/// have left its own numbers there.
pub(in super::super) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    slot: u16,
) -> Result<(), StepError> {
    cx.set(usize::from(f.at) + PICKS_AT, 2, u64::from(slot))?;
    cx.set(usize::from(f.at) + KINDS_AT, 2, 0)
}

/// What a visit of the part comes to.
pub(in super::super) enum Said {
    /// The kinds are known: these rows, `(kind, amount)`.
    Pay([(u8, u8); 2]),
    /// A question stands above the frame.
    Asked,
    /// Too few of the counters can go.
    Short,
}

/// The object whose counters the activation at `at` takes, its source or, with `on` [`OF_PICK`], the permanent
/// picked, and the kinds said so far.
fn said<G: EmitStore + ?Sized>(g: &mut G, at: usize, on: u8) -> Option<(ObjRef, [u8; 2])> {
    let r = g.regions();
    let frames = r.frames;
    let two = |i: usize| <[u8; 2]>::try_from(frames.get(at + i..at + i + 2)?).ok();
    let kinds = two(KINDS_AT)?;
    if on == OF_PICK {
        let slot = u16::from_le_bytes(two(PICKS_AT)?);
        let incarnation = r.slots.get(usize::from(slot))?.incarnation;
        return Some((ObjRef { slot, incarnation }, kinds));
    }
    let src = <[u8; 4]>::try_from(frames.get(at + OBJ..at + OBJ + 4)?).ok()?;
    Some((ObjRef::from_u32(u32::from_le_bytes(src)), kinds))
}

/// The kinds on that object ([`said`]) that can be said next, into `out`: `barred` holds a
/// bit for each of the first eight that can't go.
pub(in crate::control) fn left<G: EmitStore + ?Sized>(
    g: &mut G,
    (at, on): (usize, u8),
    barred: u8,
    out: &mut [u8; 256],
) -> usize {
    let Some((src, before)) = said(g, at, on) else {
        return 0;
    };
    let mut there = [0u8; 256];
    let held = crate::exec::kinds_of(g, src.to_u32(), &mut there);
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(src.slot)) else {
        return 0;
    };
    let open = crate::exec::open_kinds(there.get(..held).unwrap_or(&[]), barred).filter(|&k| {
        // Engine point (CR 118.3): wrong, a counter that was said already is there still.
        let again = gx_state::mutant::on("cost-counter-kind-said-too-often");
        let gone = before.iter().filter(|&&b| b == k && !again).count();
        counter::counters_in(r.counter_spill, s, k) as usize > gone
    });
    out.iter_mut().zip(open).map(|(o, k)| *o = k).count()
}

/// Asks for the next of the `amount` kinds off `src` ([`OF_COST`] or [`OF_PICK`]), or says them when all are known.
pub(in super::super) fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (src, on): (ObjRef, u8),
    amount: u8,
) -> Result<Said, StepError> {
    let at = usize::from(f.at);
    let seat = cx.read(at + SEAT, 1) as u8;
    let barred = barred(cx, (usize::from(src.slot), seat), src);
    for i in 0..amount.min(MOST) {
        if cx.read(at + KINDS_AT + usize::from(i), 1) != 0 {
            continue;
        }
        let mut open = [0u8; 256];
        let n = left(cx.g, (at, on), barred, &mut open);
        // Engine point (CR 601.2h): wrong, the kind with the lowest id goes and nobody is asked.
        if n > 1 && !gx_state::mutant::on("cost-counter-kinds-not-asked") {
            let spec = choose::Spec {
                kind: kind::OPTION,
                seat,
                min: 1,
                max: 1,
                apnap: false,
                dest: f.at,
                reg: 0,
            };
            let q = choose::push(cx, &spec)?;
            option::set_counter_kinds(cx, q, on)?;
            option::bar(cx, q, barred.into())?;
            return Ok(Said::Asked);
        }
        let [first, ..] = open;
        if n == 0 {
            return Ok(Said::Short);
        }
        cx.set(at + KINDS_AT + usize::from(i), 1, u64::from(first))?;
    }
    let (a, b) = (
        cx.read(at + KINDS_AT, 1) as u8,
        cx.read(at + KINDS_AT + 1, 1) as u8,
    );
    Ok(Said::Pay(match b {
        0 => [(a, 1), (0, 0)],
        _ if a == b => [(a, 2), (0, 0)],
        _ => [(a, 1), (b, 1)],
    }))
}

/// The kinds on `src` that an effect says can't go, a bit for each of the first eight (CR 614.17b).
fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (usize, u8),
    src: ObjRef,
) -> u8 {
    if !super::watched(cx) {
        return 0;
    }
    let mut there = [0u8; 256];
    let n = crate::exec::kinds_of(cx.g, src.to_u32(), &mut there);
    let mut out = 0;
    for (i, &k) in there.iter().take(n).enumerate().take(8) {
        out |= u8::from(cant(cx, K::RemoveCounters, at, u32::from(k) | 1 << 8)) << i;
    }
    out
}

/// Takes `kind`, the answer, into the activation at `at`.
pub(in crate::control) fn answered<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    kind: u32,
) -> Result<(), StepError> {
    let word = usize::from(at) + KINDS_AT;
    let next = word + usize::from(cx.read(word, 1) != 0);
    cx.set(next, 1, u64::from(kind & 0xff))
}
