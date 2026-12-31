//! `gx-core::control::activate::costs::power`: the pick list of a leg that taps
//! creatures for their total power (CR 702.122a crew, 702.171a saddle, 702.194a teamwork).
//!
//! The cost stage of an ability or a cast answers such a leg with one pick list, as delve
//! does (`cast::delve`): an `OBJECT` `Choose` frame over the frame that pays,
//! its candidates marked once when it opens ([`run`]). A pick taps nothing: it
//! changes the frame's pick set and its running total, a signed word (CR 107.1b)
//! in the frame's `filter` field. `DONE` is listed once the total reaches `n`,
//! and the picks are delivered whole ([`rows`]): every creature taps in one
//! batch, so a replacement or a "becomes tapped" trigger sees one payment
//! (CR 601.2h, 603.2, D4) and an activation given up before `DONE` has tapped
//! nothing (CR 734.1). The decisions are one per creature, then `DONE`.
//!
//! A creature is offered only while the total stays reachable after it
//! ([`open`]), so one whose negative power (CR 107.1b) would leave every
//! completion short is no pick; the list ends by itself when none is left.
//!
//! Cost: one walk of the leg's candidates when the list opens; each prompt
//! after it reads the marked creatures' power only.

use core::mem::offset_of;

use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::emit::{LINK_BY_VALUE, act_kind};
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_view::derive::Buffer;

use super::super::super::choose::{self, kind};
use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, cast, pay};
use super::super::{SLOT_WORDS, frame_ability, stage};
use super::{PART, Paid, SLOT_BASE, Who, chosen_leg, fit_set, tap, who};
use crate::act::acts_on;
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::marks::link::{CREWED, SADDLED, tag};

/// The running total of the pick list at `at`: the `Choose` frame's `filter`
/// word, which an `OBJECT` frame never reads otherwise.
pub(crate) const TOTAL: usize = offset_of!(FrameChoose, filter);

/// The pick list a `Choose` frame is: the leg it pays, the payer, and the slot of what it is paid for.
pub(crate) struct List {
    leg: Leg,
    seat: u8,
    host: u16,
}

/// Whether the `Choose` frame at `at` is the pick list of a power-sum leg
/// (module docs): an `OBJECT` choice whose destination is an `Activate` or `Cast`
/// frame in its cost stage, paying a [`spell_legs::taps_power`] leg.
pub(crate) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<List> {
    if cx.read(at + offset_of!(FrameChoose, ckind), 1) as u8 & 0x0f != kind::OBJECT {
        return None;
    }
    let dest = cx.read(at + offset_of!(FrameChoose, dest), 2) as u16;
    let a = cx.frame(dest)?;
    let (leg, seat, host) = match a.kind {
        FrameKind::Activate if a.pc == stage::COSTS => {
            let ab = frame_ability(cx, a)?;
            let w = who(cx, a, &ab);
            (chosen_leg(cx, a, &ab)?.0, w.0, w.1)
        }
        FrameKind::Cast if a.pc == cast::stage::COSTS => {
            let o = cast::obj(cx, a);
            (cast::costs::cost_leg(cx, a, o)?, pay::payer(cx, a), o.slot)
        }
        _ => return None,
    };
    spell_legs::taps_power(leg.kind).then_some(List { leg, seat, host })
}

/// The slots of the objects of `set` that add to the total a leg of `kind` of what is in `host` asks for
/// ([`super::adds`]): one with 0 or below adds nothing (CR 107.1b). `chars` must be pulled.
pub(in crate::control) fn adding<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &SlotSet,
    (host, kind): (u16, (u8, u16)),
) -> impl Iterator<Item = usize> {
    // Engine point (wrong): each takes a place where it adds nothing.
    let all = gx_state::mutant::on("a-creature-without-power-takes-room");
    members(set, 0).filter(move |&si| all || super::adds(cx, (si, host), kind) > 0)
}

/// The most power that the creatures `set` have together for a leg of `kind` of what is in `host`: the payer leaves out each
/// with a power below 0 (CR 107.1b). `chars` must be pulled.
pub(in crate::control) fn reach<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &SlotSet,
    (host, kind): (u16, u8),
) -> i64 {
    let each = members(set, 0).map(|si| tap::power(cx, (si, host), kind).max(0));
    each.sum()
}

/// The pick list's total so far, signed (CR 107.1b).
fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> i64 {
    // Fits: the i16 `admit` stored as a u16, read back bit for bit.
    i64::from(cx.read(at + TOTAL, 2) as u16 as i16)
}

/// Whether the total reaches the leg's `n` (CR 702.122a): signed, so a total
/// below 0 is short of every `n`.
pub(crate) fn reached<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    p: &List,
) -> bool {
    // Engine point (CR 702.122a): crew stops one power short of its number.
    let n = i64::from(p.leg.n) - i64::from(gx_state::mutant::on("crew-one-power-short"));
    total(cx, at) >= n
}

/// The creatures the list may offer next (CR 702.122a, 107.1b), as a set: each
/// marked, unpicked candidate after whose pick some set of the others still
/// brings the total to `n`. That is the running total, plus the candidate's
/// power, plus every other candidate's positive power; so a candidate of power 0
/// or more is always in while the leg is payable, and one of negative power only
/// while the total has that much to spare. `chars` must be pulled.
pub(crate) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    p: &List,
) -> SlotSet {
    let kind = p.leg.kind;
    let mut all: SlotSet = [0; SLOT_WORDS];
    {
        let v = cx.d.view();
        for i in 0..cx.g.regions().slots.len() {
            if choose::object::member(cx.g, &v, at, p.seat, i)
                && !choose::picked_slot(cx.g, at, i)
                && let Some(w) = all.get_mut(i / 32)
            {
                *w |= 1 << (i % 32);
            }
        }
    }
    let spare = total(cx, at) + reach(cx, &all, (p.host, kind)) - i64::from(p.leg.n);
    let mut set = all;
    for si in members(&all, 0) {
        if spare + tap::power(cx, (si, p.host), kind).min(0) < 0
            && let Some(word) = set.get_mut(si / 32)
        {
            *word &= !(1 << (si % 32));
        }
    }
    set
}

/// The list's decisions in canonical order: each creature [`open`] as
/// `CHOOSE | slot + 16`, then `DONE` once the total reaches `n`.
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    p: &List,
    sink: &mut Sink,
) {
    let set = open(cx, at, p);
    for si in members(&set, 0) {
        if !sink.push(code(class::CHOOSE, si as u32 + SLOT_BASE)) {
            return;
        }
    }
    if reached(cx, at, p) {
        sink.push(code(class::DONE, 0));
    }
}

/// Answers the list's decision (CR 702.122a): `DONE` once the total reaches
/// `n`; a pick of a creature that is [`open`] counts its power in the total
/// (CR 107.1b), saturating at the `i16` bounds, past which a total is over or
/// short of every `n` either way. Nothing is tapped.
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    p: &List,
    action: u32,
) -> Result<(), StepError> {
    let (picked, max) = (
        cx.read(at + offset_of!(FrameChoose, picked), 1),
        cx.read(at + offset_of!(FrameChoose, max), 1),
    );
    if class_of(action) == class::DONE {
        let done = if reached(cx, at, p) { max } else { picked };
        return if done == max {
            cx.set(at + offset_of!(FrameChoose, picked), 1, max)
        } else {
            Err(StepError::OutOfRange)
        };
    }
    let si = arg_of(action)
        .checked_sub(SLOT_BASE)
        .filter(|_| class_of(action) == class::CHOOSE)
        .ok_or(StepError::OutOfRange)? as usize;
    let set = open(cx, at, p);
    if set
        .get(si / 32)
        .is_none_or(|word| word & (1 << (si % 32)) == 0)
    {
        return Err(StepError::OutOfRange);
    }
    let t = total(cx, at) + tap::power(cx, (si, p.host), p.leg.kind);
    let t = t.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
    cx.set(at + TOTAL, 2, u64::from(t as u16))?;
    // `bounds` reports `min - picked`: one more pick while short, none once
    // `DONE` is listed (the floor is power, not a count).
    let short = i64::from(t) < i64::from(p.leg.n);
    cx.set(
        at + offset_of!(FrameChoose, min),
        1,
        if short {
            picked.saturating_add(2).min(255)
        } else {
            0
        },
    )?;
    // Engine point (CR 601.2h, 702.122a): the old rule tapped a creature at its pick.
    if gx_state::mutant::on("crew-taps-at-pick")
        && let (Some(f), Some(inc)) = (
            cx.frame(at as u16),
            cx.g.regions().slots.get(si).map(|s| s.incarnation),
        )
    {
        let o = ObjRef {
            slot: si as u16,
            incarnation: inc,
        };
        super::emit(cx, f, &Event::tap(0, o.to_u32()))?;
    }
    let bit = at + choose::SET + si / 8;
    let b = cx.read(bit, 1);
    cx.set(bit, 1, b | 1 << (si % 8))?;
    cx.set(
        at + offset_of!(FrameChoose, picked),
        1,
        picked.saturating_add(1),
    )
}

/// The link id that notes who was tapped for a leg of `kind`: crewed (CR 702.122b, 702.122c) or
/// saddled (CR 702.171c). `None` for the cost of any other ability, and in a program none of whose
/// filters asks (`gx_prog::rare::CREWED`).
fn noted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<u16> {
    if cx.env.derive.prog.rare() & gx_prog::rare::CREWED == 0
        || gx_state::mutant::on("crewed-never-noted")
    {
        return None;
    }
    match of(cx, at)?.leg.kind {
        leg::TAP_POWER => Some(CREWED),
        spell_legs::TAP_POWER_SADDLE => Some(SADDLED),
        _ => None,
    }
}

/// Notes under `link` ([`noted`]) that `o` was tapped for `of`, the permanent whose ability is
/// paid for. A pair noted before this turn keeps its one row.
#[cold]
#[inline(never)]
fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    (link, of): (u16, u32),
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let row = Event::new(EventKind::LinkSet, b)
        .with_a(o.to_u32())
        .with_b(u32::from(link) | u32::from(tag(of)) << 16)
        .with_cause(LINK_BY_VALUE);
    cx.emit_with(&row, &[]).map(|_| ())
}

/// Delivers the picks: stages each picked creature's tap row, ascending, and
/// returns how many, for one batch after the frame pops (CR 601.2h; `choose`).
/// In a program that asks what crewed a permanent each is noted too ([`note`]).
pub(crate) fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<usize, StepError> {
    let crewed = noted(cx, at).map(|link| {
        let dest = cx.read(at + offset_of!(FrameChoose, dest), 2) as usize;
        (link, cx.read(dest + super::OBJ, 4) as u32)
    });
    let mut n = 0;
    for i in 0..cx.g.regions().slots.len() {
        if !choose::picked_slot(cx.g, at, i) {
            continue;
        }
        let Some(inc) = cx.g.regions().slots.get(i).map(|s| s.incarnation) else {
            continue;
        };
        let o = ObjRef {
            slot: i as u16,
            incarnation: inc,
        };
        super::super::super::step::stage(cx, n, Event::tap(0, o.to_u32()))?;
        if let Some(pair) = crewed {
            note(cx, o, pair)?;
        }
        n += 1;
    }
    if acts_on::heard(cx.env.derive.prog) {
        return acts(cx, at, n);
    }
    Ok(n)
}

/// Stages after the `n` tap rows that each of those creatures crews or saddles the permanent whose ability is paid
/// for (CR 702.122b, 702.171c), and returns how many rows there are then.
#[cold]
#[inline(never)]
fn acts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    n: usize,
) -> Result<usize, StepError> {
    let Some(list) = of(cx, at) else {
        return Ok(n);
    };
    // Engine point (CR 702.171c): wrong, a creature that saddles crews.
    let crews = gx_state::mutant::on("saddles-is-crews");
    let kind = match list.leg.kind {
        leg::TAP_POWER => act_kind::CREWS,
        spell_legs::TAP_POWER_SADDLE if crews => act_kind::CREWS,
        spell_legs::TAP_POWER_SADDLE => act_kind::SADDLES,
        _ => return Ok(n),
    };
    let dest = cx.read(at + offset_of!(FrameChoose, dest), 2) as usize;
    let to = cx.read(dest + super::OBJ, 4) as u32;
    // Engine point (CR 702.122b): wrong, those that crew together do it once.
    let once = gx_state::mutant::on("crew-together-once");
    let acting = if once { n.min(1) } else { n };
    for i in 0..acting {
        let by = cx.env.staged.get(i).map_or(0, |ev| ev.a);
        let ev = acts_on::event(kind, list.seat, (by, to));
        super::super::super::step::stage(cx, n + i, ev)?;
    }
    Ok(n + acting)
}

/// The cost stage's arm for a [`leg::TAP_POWER`] leg (CR 702.122a): opens the
/// pick list, then, once it has popped and tapped its creatures, moves on. The
/// leg is failed, so the activation rolls back, when its candidates cannot
/// reach `n` (CR 601.2h, 734.1).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    w: Who,
    l: &Leg,
    (part, nx): (u8, u8),
) -> Result<Paid, StepError> {
    let at = f.at as usize;
    if part >> 4 != 0 {
        // The list popped and its batch is paid.
        cx.set(at + PART, 1, u64::from(nx))?;
        return Ok(Paid::On(Flow::Continue));
    }
    // The frame's body is zeroed at push, so the nibble names the leg's first
    // entry; it goes to 1 while the list is open.
    cx.set(at + PART, 1, u64::from((part & 15) | 0x10))?;
    let cands = fit_set(cx, l, w);
    if reach(cx, &cands, (w.1, l.kind)) < i64::from(l.n) {
        return Ok(Paid::Fail);
    }
    if members(&cands, 0).next().is_none() {
        // `n` is 0 and nobody to tap: nothing to ask (CR 702.122a).
        cx.set(at + PART, 1, u64::from(nx))?;
        return Ok(Paid::On(Flow::Continue));
    }
    open_list(cx, (f, w.0), l, &cands)?;
    Ok(Paid::On(Flow::Continue))
}

/// Opens the list of `seat` for the leg `l` of frame `f` over the creatures `cands`, which can pay it.
pub(in crate::control) fn open_list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    l: &Leg,
    cands: &SlotSet,
) -> Result<(), StepError> {
    let list = choose::push(
        cx,
        &choose::Spec {
            kind: kind::OBJECT,
            seat,
            // The floor is the leg's power, not a count: [`list`] decides
            // `DONE`. `min` is only what `choose::bounds` reports: one more
            // pick while the total is short ([`answer`] keeps it so).
            min: u8::from(l.n > 0),
            max: u8::MAX,
            apnap: false,
            dest: f.at,
            reg: 0,
        },
    )?;
    for si in members(cands, 0) {
        choose::object::mark(cx, list, si as u16)?;
    }
    Ok(())
}
