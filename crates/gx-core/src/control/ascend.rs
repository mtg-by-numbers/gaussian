//! `gx-core::control::ascend`: the static abilities that give their controller a designation for
//! the rest of the game: ascend (CR 702.131b, 702.131c, 702.131d) and storied (CR 702.195a to
//! 702.195c). One walk serves both; [`face_gives`] and [`earned`] hold what differs.
//!
//! Ascend on a permanent is a static ability (not a CR 704 state-based action):
//! as soon as its controller controls ten or more permanents and does not have
//! the city's blessing, that player gets the city's blessing for the rest of
//! the game (CR 702.131b, 702.131c), and continuous effects are reapplied
//! before checking for triggered abilities (CR 702.131d). Storied is the same with an enduring
//! story for three or more permanents that are artifacts, legendary or Sagas, each counted once.
//!
//! When `!prog.has_ascend()`, both entry points ([`hook`] from
//! `control::priority::sba_hook` and [`grant_before_triggers`] from
//! `trigger::after_write`) return immediately after one flag read.
//!
//! Design: [09-sba.md](../../../../docs/hld/09-sba.md), [06-layers.md](../../../../docs/hld/06-layers.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_prog::subtype_kinds::ty::ARTIFACT;
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::FramePriority;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone::{self, status};
use gx_view::ce::part::{CardMasks, Program, static_cond};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Facts, PullCx, Source, View, ViewId};
use gx_view::sba_cand;

use super::priority::flag as prio_flag;
use super::{Ctx, Flow, FrameKind, GameStore, StepError, sba};
use crate::act;
use crate::trigger::TrigError;

const FLAGS: usize = offset_of!(FramePriority, flags);
const BLESSING_BIT: u8 = 1 << designation::CITYS_BLESSING;
const STORY_BIT: u8 = 1 << designation::ENDURING_STORY;
/// Every designation bit an ability this module checks can give.
const GIVEN: u8 = BLESSING_BIT | STORY_BIT;
/// The most rows one check stages: each seat gains or, at an engine point, loses each.
const ROWS: usize = 16;

/// The designation bits the static abilities of face `(card, face)` can give (CR 702.131b,
/// 702.195a).
fn face_gives(prog: &dyn Program, card: u16, face: u8) -> u8 {
    let n = prog.statics(card, face).len().min(usize::from(u8::MAX));
    (0..n as u8)
        .filter(|&i| prog.static_cond(card, face, i) == static_cond::TEN_PERMANENTS)
        .fold(0, |m, i| {
            let id = prog.static_cond_arg(card, face, i).0;
            m | gx_view::ce::designations_given(static_cond::TEN_PERMANENTS, id)
        })
}

/// What one seat controls, as the abilities count it.
#[derive(Clone, Copy, Default)]
struct Board {
    /// Its permanents.
    all: u16,
    /// Those of them that are an artifact, legendary or a Saga.
    story: u16,
}

/// The phased-in permanents, each with its slot and its controller: the one byte of its characteristics
/// that every one of them is asked for.
fn permanents<'a>(
    f: &'a Facts<'a>,
    v: &'a View<'a>,
) -> impl Iterator<Item = (usize, &'a Slot, usize)> + 'a {
    zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n))
        .iter()
        .filter_map(move |&si| {
            let si = usize::from(si);
            let slot = f.slots.get(si)?;
            if slot.status & status::PHASED_OUT != 0 {
                return None;
            }
            let ctl = chars::controller_at(v, si).unwrap_or_else(|| slot.controller());
            Some((si, slot, usize::from(ctl)))
        })
}

/// The designation bits each live seat gets now: those it does not have, that an ability of a
/// permanent it controls gives, for what it controls among the phased-in permanents (CR 702.131b,
/// 702.195a, 702.26b, 708.2a, 613.1b, 613.1f).
///
/// What the permanents give is asked first ([`given_by`]): in nearly every check nothing gives
/// anything, and then nobody's permanents are counted.
///
/// Requires `ViewId::Chars` to be current in `d`.
fn gains<G: Source + ?Sized, D: Buffer + ?Sized>(g: &G, d: &D, prog: &dyn Program) -> [u8; 8] {
    let f = g.facts();
    let n_seats = f.n_seats.min(f.n).min(8);
    let mut need = [0u8; 8];
    // Only what a card of the set gives: an ascend set whose seats all have the blessing is done.
    let given = GIVEN & prog.gives_designations();
    for (i, (s, need)) in f.seats.iter().take(n_seats).zip(&mut need).enumerate() {
        if f.left & (1u8 << i) == 0 {
            *need = given & !s.designations;
        }
    }
    if need == [0; 8] {
        return need;
    }
    let v = d.view();
    let gives = given_by(prog, &f, &v, &need);
    for (need, gives) in need.iter_mut().zip(&gives) {
        *need &= gives;
    }
    if need == [0; 8] {
        return need;
    }
    let outlasts = |rec: &_| super::step::outlasts_phasing(prog, rec);
    if gx_view::ce::watch(g, &v, gx_view::ce::Point::Check, &outlasts, &mut []).total != 0 {
        return [0; 8];
    }
    let mut boards = [Board::default(); 8];
    for (si, _, ctl) in permanents(&f, &v) {
        let Some(b) = boards.get_mut(ctl) else {
            continue;
        };
        b.all = b.all.saturating_add(1);
        if given & STORY_BIT != 0 {
            let kinds = chars::get(&v, si).map_or(0, |e| story_kinds(prog, &e));
            b.story = b.story.saturating_add(kinds);
        }
    }
    for (need, b) in need.iter_mut().zip(&boards) {
        *need &= earned(b);
    }
    need
}

/// What the abilities of each seat's phased-in, face-up permanents give of what the seat needs
/// (`need`, a byte for each seat), the components of a merged permanent included.
///
/// While nothing copies, a permanent's abilities are its own card's, and the program's table of the
/// cards with a static ability on any face ([`CardMasks::statics`], which the statics pass of
/// `gx_view::ce` goes by) says of most that they give nothing: one bit test. With a copy on the
/// battlefield, or a program without the table, every permanent's abilities are read.
fn given_by(prog: &dyn Program, f: &Facts<'_>, v: &View<'_>, need: &[u8; 8]) -> [u8; 8] {
    let copies = chars::copies(v.ce_orders);
    let table = (!copies)
        .then(|| prog.card_masks().map(|m| m.statics))
        .flatten();
    // Engine point (CR 702.131b): wrong, a permanent that gives is passed over as if its card had no
    // static ability.
    let none = gx_state::mutant::on("designation-giver-passed-over");
    let mut gives = [0u8; 8];
    for &si in zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n)) {
        let si = usize::from(si);
        let Some(slot) = f.slots.get(si) else {
            continue;
        };
        if none
            || table.is_some_and(|w| !CardMasks::has(w, slot.card))
            || slot.status & (status::PHASED_OUT | status::FACE_DOWN) != 0
        {
            continue;
        }
        let ctl = chars::controller_at(v, si).unwrap_or_else(|| slot.controller());
        let (Some(gives), Some(&need)) =
            (gives.get_mut(usize::from(ctl)), need.get(usize::from(ctl)))
        else {
            continue;
        };
        if need & !*gives != 0
            && chars::flags_at(v.chars, si) & ch_flag::LOST_ALL == 0
            && let Some((card, face)) = chars::ability_face(prog, copies, slot, v.chars, si)
        {
            *gives |= face_gives(prog, card, face);
        }
    }
    if gx_state::event::emit::patch::any_part(f.patches_free) {
        merged_gives((prog, f.patches, v), permanents(f, v), &mut gives);
    }
    gives
}

/// Adds to `gives`, a byte for each seat, what the components under the top of each merged permanent give
/// (CR 702.140e).
#[cold]
#[inline(never)]
fn merged_gives<'a>(
    (prog, patches, v): (&dyn Program, &[Patch], &View<'_>),
    permanents: impl Iterator<Item = (usize, &'a Slot, usize)>,
    gives: &mut [u8; 8],
) {
    let at = (chars::copies(v.ce_orders), patches);
    for (si, slot, ctl) in permanents {
        if chars::flags_at(v.chars, si) & ch_flag::LOST_ALL == 0
            && let Some(gives) = gives.get_mut(ctl)
        {
            chars::lower_ability_faces(prog, at, slot, v.chars, si)
                .for_each(|(card, face)| *gives |= face_gives(prog, card, face));
        }
    }
}

/// How often a permanent counts for storied: once if it is an artifact, legendary or a Saga
/// (CR 702.195a).
fn story_kinds(prog: &dyn Program, e: &ChEntry) -> u16 {
    let saga = prog.saga_subtype();
    let kinds = [
        chars::types(e) & ARTIFACT != 0,
        sba_cand::supertypes(e) & sba_cand::ty::LEGENDARY != 0,
        saga != 0 && chars::has_subtype(prog, e, saga),
    ];
    let n = kinds.into_iter().map(u16::from).sum::<u16>();
    // Engine point (CR 702.195a): wrong, a legendary artifact counts twice.
    if n > 1 && gx_state::mutant::on("story-counts-each-kind") {
        n
    } else {
        n.min(1)
    }
}

/// The designation bits what is on `b` is enough for (CR 702.131b, 702.195a).
fn earned(b: &Board) -> u8 {
    // Engine point (CR 702.195a): wrong, two are enough for a story.
    let story = b.story >= 3 || b.story == 2 && gx_state::mutant::on("storied-at-two");
    (u8::from(ascended(b.all)) * BLESSING_BIT) | (u8::from(story) * STORY_BIT)
}

/// The `Designate` rows of `gains`, seats ascending, then those [`one_seat_point`] adds.
fn rows<G: Source + ?Sized>(g: &G, gains: &[u8; 8], batch: u16) -> ([Event; ROWS], usize) {
    let mut out = [Event::ZERO; ROWS];
    let mut n = 0usize;
    let mut push = |ev| {
        if let Some(dst) = out.get_mut(n) {
            *dst = ev;
            n += 1;
        }
    };
    for (seat, &bits) in gains.iter().enumerate() {
        for id in [designation::CITYS_BLESSING, designation::ENDURING_STORY] {
            if bits & (1 << id) != 0 {
                push(
                    Event::new(K::Designate, batch)
                        .with_seat(seat as u8)
                        .with_c(u32::from(id)),
                );
            }
        }
    }
    one_seat_point(g, gains, batch, &mut push);
    (out, n)
}

/// Seat-check hook run from [`super::priority::sba_hook`] after durations and
/// a departure's rest, before SBAs and triggers (CR 702.131b, 117.5). Costs
/// one flag read when the program has no permanent with ascend or storied.
#[inline]
pub fn hook<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    if !cx.env.derive.prog.has_ascend() {
        return Ok(None);
    }
    hook_cold(cx)
}

#[cold]
#[inline(never)]
fn hook_cold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Option<Flow>, StepError> {
    let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority) else {
        return Ok(None);
    };
    cx.env
        .derive
        .pull(&*cx.g, cx.d, ViewId::Chars)
        .map_err(super::derive_error)?;
    let gains = gains(&*cx.g, cx.d, cx.env.derive.prog);
    if gains == [0; 8] {
        return Ok(None);
    }
    let (rows, n) = rows(&*cx.g, &gains, 0);
    if let Some(batch) = rows.get(..n) {
        act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut cx.env.derive, batch, &[], &[])
            .map_err(|e| super::act_error(e, StepError::Derive))?;
    }
    let at = top.at as usize + FLAGS;
    let fl = cx.read(at, 1) as u8;
    cx.set(at, 1, (fl & !(sba::QUIET | prio_flag::LOOP_DONE)) as u64)?;
    Ok(Some(Flow::Continue))
}

/// Grants the city's blessing and an enduring story inside `act`'s post-write phase right before
/// `trigger::after_write` pulls `trig_index` and `chars`, so continuous effects
/// gated on them are reapplied before triggered abilities check
/// (CR 702.131b, 702.131d, 702.195c).
#[cold]
#[inline(never)]
pub(crate) fn grant_before_triggers<
    J: Journal,
    L: FullLog + ?Sized,
    G: EmitStore + Source + ?Sized,
>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    batch: u16,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 702.131d): wrong, the blessing waits for the seat
    // check after the triggers have looked.
    if gx_state::mutant::on("ascend-after-triggers") {
        return Ok(());
    }
    pcx.pull(&*g, &mut *d, ViewId::Chars)
        .map_err(TrigError::Derive)?;
    let mut gains = gains(&*g, &*d, pcx.prog);
    // Engine point (CR 702.195c): wrong, a story waits as the blessing does above.
    if gx_state::mutant::on("story-after-triggers") {
        gains.iter_mut().for_each(|m| *m &= !STORY_BIT);
    }
    if gains == [0; 8] {
        return Ok(());
    }
    let (rows, n) = rows(&*g, &gains, batch);
    for ev in rows.iter().take(n) {
        emit::<J, L, G>(g, d, log, ev, &[])?;
    }
    Ok(())
}

/// Whether a seat with `n` permanents gets the city's blessing (CR 702.131b).
#[inline]
fn ascended(n: u16) -> bool {
    n >= 10 || nine_point(n)
}

/// Engine point (CR 702.131b): wrong, nine permanents give the blessing.
/// Debug builds only.
#[cold]
fn nine_point(n: u16) -> bool {
    n == 9 && gx_state::mutant::on("ascend-at-nine")
}

/// Engine point (CR 702.131c): wrong, the city's blessing has one holder,
/// as the monarch has (`exec::status` reads it too). Debug builds only.
#[cold]
pub(crate) fn one_holder_point() -> bool {
    gx_state::mutant::on("blessing-one-holder")
}

/// With [`one_holder_point`] on, an `Undesignate` row in `batch` for each
/// seat that holds the blessing as those of `gains` get it.
#[cold]
fn one_seat_point<G: Source + ?Sized>(
    g: &G,
    gains: &[u8; 8],
    batch: u16,
    push: &mut impl FnMut(Event),
) {
    if !one_holder_point() || gains.iter().all(|m| m & BLESSING_BIT == 0) {
        return;
    }
    let f = g.facts();
    let seats = f.seats.iter().zip(gains).take(f.n_seats.min(8));
    for (i, (s, gain)) in seats.enumerate() {
        if gain & BLESSING_BIT == 0 && s.designations & BLESSING_BIT != 0 {
            push(
                Event::new(K::Undesignate, batch)
                    .with_seat(i as u8)
                    .with_c(u32::from(designation::CITYS_BLESSING)),
            );
        }
    }
}
