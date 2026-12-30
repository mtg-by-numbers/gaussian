//! `gx-core::control::replace::entry::becomes`: copiable "as this enters [or is turned face up],
//! it becomes your choice of..." and coin-flip entry forms (CR 614.1c, 613.2a, 707.2, 708.11, 705.2).
//!
//! Each option is a `CopyExcept` template applied via a layer-1a `PatchAdd` + `CeAdd`
//! (`BUILTIN_ENTRY_COPY_ROUTINE`) in the same atomic batch as the `ZoneMove` or `TurnFaceUp`.
//! When the entering object is already entering as a copy of such a creature, the new patch
//! chains onto the copied permanent's patch so both effects' abilities stack and the copy's
//! own choice sets its final power and toughness (CR 707.2, 613.2a).

use gx_state::event::emit::CE_ADD_MADE;
use gx_state::event::emit::patch::{PatchBody, patch_row};
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::ObjRef;
use gx_state::zone::Cause;
use gx_view::ce::part::copy_val;
use gx_view::chars;

use super::super::{Ctx, FrameRef, GameStore, Off, StepError, act, load, stage, step_error};
use super::put_back;
use crate::act::entering::{chapter, copying, insert, own};
use crate::replace::{self as repl, ReplError, Rows, result};

/// Settles a `CHOSEN_SIZE_LINK` mark row when the entering or turning-face-up permanent
/// chooses one of its `Entry::becomes` copiable templates (CR 614.1c, 613.2a, 707.2).
#[cold]
#[inline(never)]
pub(super) fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    value: u16,
    template: u16,
) -> Result<(), StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let out = load(cx, f, &mut rows)
        .and_then(|loaded| apply_loaded(cx, f, loaded, (row, value, template), None, &mut rows));
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

/// Runs an uncalled coin-flip `Entry::becomes_coin` mark if `(row, link)` is one; returns
/// `Ok(None)` for any other mark.
#[cold]
#[inline(never)]
pub(super) fn coin_run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, link, seat): (usize, u16, Option<u8>),
) -> Result<Option<super::Flow>, StepError> {
    if link != crate::chosen::CHOSEN_SIZE_LINK {
        return Ok(None);
    }
    let Some(entry) = super::copy::entering_entry(cx, f, row).filter(|e| e.becomes_coin) else {
        return Ok(None);
    };
    let Some(seat) = seat else {
        return super::entry_drop(cx, f, row).map(Some);
    };
    flip_coin(cx, f, row, seat, entry.becomes)?;
    Ok(Some(super::Flow::Continue))
}

/// Resolves an uncalled coin-flip `Entry::becomes_coin` mark row without posing a choice
/// (CR 614.1c, 613.2a, 705.2): draws 0 (heads) or 1 (tails), stages the `Chance` event
/// and attaches the chosen template patch in the same batch.
#[cold]
#[inline(never)]
fn flip_coin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    seat: u8,
    templates: [u16; 3],
) -> Result<(), StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    let out = flip_in(cx, f, (row, seat, templates), &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn flip_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, seat, templates): (usize, u8, [u16; 3]),
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let loaded = load(cx, f, rows)?;
    let x = draw_coin(cx, rows, f)?;
    let template = templates
        .get(x as usize)
        .copied()
        .filter(|&t| t != 0)
        .ok_or(StepError::BadFrame(f.at))?;
    let batch = rows.rows().get(row).map_or(0, |r| r.batch);
    let coin = Event::chance(batch, Purpose::Coin, 2, x, C::FLAG)
        .with_seat(seat)
        .with_c(gx_view::repl_index::chance::UNCALLED);
    apply_loaded(cx, f, loaded, (row, x as u16, template), Some(coin), rows)
}

/// Draws an uncalled coin result in `0..2`, advancing past any earlier staged `Rng` chance rows.
fn draw_coin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &Rows<'_>,
    f: FrameRef,
) -> Result<u32, StepError> {
    if C::FLAG == SourceFlag::Rng {
        let rng =
            Xoshiro256::from_bytes(&cx.g.regions().header.rng).ok_or(StepError::BadFrame(f.at))?;
        let mut r = Rng::new(rng);
        for ev in rows.rows() {
            if ev.event_kind() == Some(K::Chance) && ev.flags() == SourceFlag::Rng as u8 {
                let p = Purpose::from_u8(ev.cause).unwrap_or(Purpose::Coin);
                let _ = r.chance(p, ev.a.max(1));
            }
        }
        let v = if let Some(st) = cx.env.chance.generator() {
            *st = r.state;
            cx.env.chance.chance(Purpose::Coin, 2)
        } else {
            Rng::new(r.state).chance(Purpose::Coin, 2)
        };
        return v.map_err(|_| StepError::BadFrame(f.at));
    }
    cx.env
        .chance
        .chance(Purpose::Coin, 2)
        .map_err(|_| StepError::BadFrame(f.at))
}

/// Whether the staged `CeAdd` row at `ce_at` ends at cleanup (`dur::END_OF_TURN`).
fn is_eot(rows: &Rows<'_>, ce_at: usize, staging: &[u16]) -> bool {
    let Some(ev) = rows.rows().get(ce_at) else {
        return false;
    };
    let start = ev.a as usize;
    staging
        .get(start..start + gx_state::event::emit::RECORD_WORDS)
        .and_then(gx_state::event::emit::record_from_words)
        .is_some_and(|r| r.dur_kind == gx_state::event::emit::dur::END_OF_TURN)
}

/// Stages one `PatchAdd` for `(parent, template)` at `at`, returning its new patch id.
fn stage_patch<G: GameStore>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    (batch, parent, template): (u16, u8, u16),
    f: FrameRef,
) -> Result<u8, StepError> {
    let bad = |e: ReplError| step_error(act::ActError::Replace(e), f);
    let id = copying::new_patch(g, rows).map_err(bad)?;
    let body = PatchBody {
        parent,
        template,
        size: None,
    };
    let ev = Event::new(K::PatchAdd, batch)
        .with_b(patch_row(&body))
        .with_c(u32::from(id))
        .with_flags(CE_ADD_MADE);
    insert(rows, at, ev).map_err(bad)?;
    Ok(id)
}

/// Whether `rec` is a live layer-1a copy effect applying to slot `si` (`me`).
fn affects_slot<B: ?Sized>(
    r: &gx_state::event::Regions<'_, B>,
    rec: &gx_state::store::d06_layers::CeRecord,
    si: usize,
    me: u32,
) -> bool {
    if gx_state::event::emit::record_layer(rec) != gx_view::ce::part::layer::L1A {
        return false;
    }
    if rec.scope == me {
        return true;
    }
    if rec.scope >= gx_state::event::emit::ce_scope::SET {
        let words = r.slots.len() / 16;
        let set = (rec.scope - gx_state::event::emit::ce_scope::SET) as usize;
        return r
            .locked
            .get(set * words + si / 16)
            .is_some_and(|w| w & (1 << (si % 16)) != 0);
    }
    false
}

/// If `me` (slot `si`) is currently under a temporary (`END_OF_TURN`) layer-1a copy effect,
/// returns the permanent's underlying lasting `(card, face, patch)` underneath it.
fn underlying_face_under_eot<G: GameStore>(g: &mut G, si: usize, me: u32) -> Option<(u16, u8, u8)> {
    use gx_state::event::emit::dur;
    let r = g.regions();
    let mut has_eot = false;
    let mut perm: Option<(u32, u32)> = None;
    for k in 0..r.ce.len() {
        if gx_state::zone::bit(r.ce_free, k) {
            continue;
        }
        let Some(rec) = r.ce.get(k) else { continue };
        if !affects_slot(&r, rec, si, me) {
            continue;
        }
        if rec.dur_kind == dur::END_OF_TURN {
            has_eot = true;
        } else if perm.is_none_or(|(ts, _)| rec.ts > ts) {
            perm = Some((rec.ts, copy_val::from_regs(rec.regs)));
        }
    }
    if !has_eot {
        return None;
    }
    if let Some((_, v)) = perm {
        return Some((copy_val::card(v), copy_val::face(v), copy_val::patch(v)));
    }
    let s = r.slots.get(si)?;
    Some((s.card, s.face, copy_val::patch(s.base)))
}

/// Attaches `template` to a temporary (`END_OF_TURN`) entry copy `ce_at`:
/// 1) older lasting `CeAdd` on own face + form (survives cleanup),
/// 2) newer temporary `CeAdd` (`ce_at`) with form OVER the temporary copy's patch.
fn attach_temp_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (mi, ce_at, mv, me, batch, template): (usize, usize, Event, u32, u16, u16),
    rows: &mut Rows<'_>,
) -> Result<(usize, usize), StepError> {
    let bad = |e: ReplError| step_error(act::ActError::Replace(e), f);
    let v = rows.rows().get(ce_at).ok_or(StepError::BadFrame(f.at))?.b;
    let (own_c, own_f, own_p) = base_face(cx, &mv, me).ok_or(StepError::BadFrame(f.at))?;
    let id_own = stage_patch(&mut *cx.g, rows, mi, (batch, own_p, template), f)?;
    let id_temp = stage_patch(
        &mut *cx.g,
        rows,
        mi + 1,
        (batch, copy_val::patch(v), template),
        f,
    )?;
    let shifted_ce = ce_at + 2 * usize::from(ce_at >= mi);
    copying::renamed(rows, (shifted_ce, id_temp), cx.env.staging).map_err(bad)?;
    let used = stage::payload_need(&mut *cx.g, rows, cx.env.staging)?;
    let v_own = copy_val::pack(own_c, own_f, id_own);
    let staged = copying::stage_record(
        &mut *cx.g,
        rows,
        shifted_ce,
        (me, batch, v_own),
        (cx.env.staging, used),
        false,
    )
    .map_err(bad)?;
    Ok((2, 2 + usize::from(staged)))
}

/// Attaches `template` to a `TurnFaceUp` under an `END_OF_TURN` copy effect:
/// 1) older lasting `CeAdd` on the underlying face + form (survives cleanup),
/// 2) newer `END_OF_TURN` `CeAdd` on the current copied face + form (wins until cleanup).
fn attach_turn_up_eot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (mi, me, batch, template): (usize, u32, u16, u16),
    (own, cur): ((u16, u8, u8), (u16, u8, u8)),
    rows: &mut Rows<'_>,
) -> Result<(usize, usize), StepError> {
    let bad = |e: ReplError| step_error(act::ActError::Replace(e), f);
    let id_own = stage_patch(&mut *cx.g, rows, mi, (batch, own.2, template), f)?;
    let id_temp = stage_patch(&mut *cx.g, rows, mi + 1, (batch, cur.2, template), f)?;
    let used1 = stage::payload_need(&mut *cx.g, rows, cx.env.staging)?;
    let s1 = copying::stage_record(
        &mut *cx.g,
        rows,
        mi + 3,
        (me, batch, copy_val::pack(own.0, own.1, id_own)),
        (cx.env.staging, used1),
        false,
    )
    .map_err(bad)?;
    let used2 = stage::payload_need(&mut *cx.g, rows, cx.env.staging)?;
    let s2 = copying::stage_record(
        &mut *cx.g,
        rows,
        mi + 3 + usize::from(s1),
        (me, batch, copy_val::pack(cur.0, cur.1, id_temp)),
        (cx.env.staging, used2),
        true,
    )
    .map_err(bad)?;
    Ok((2, 2 + usize::from(s1) + usize::from(s2)))
}

/// Attaches `template` onto `me`'s move/turn-up row `mi`.
/// Returns `(before_mi, total_added)` where `before_mi` is how many rows were inserted at/before
/// `mi` (shifting `mv`) and `total_added` is how many rows were inserted before `row`.
fn attach_patch<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (mi, mv, me, batch, template): (usize, Event, u32, u16, u16),
    rows: &mut Rows<'_>,
) -> Result<(usize, usize), StepError> {
    let bad = |e: ReplError| step_error(act::ActError::Replace(e), f);
    let existing = if mv.event_kind() == Some(K::ZoneMove) {
        copying::record_row(rows.rows(), &mv)
    } else {
        None
    };
    // Engine point (CR 611.2a, 613.2a, 708.11): wrong, ties the form's duration to the copy's.
    let wrong_dur = gx_state::mutant::on("becomes-keeps-copy-duration");
    if let Some(ce_at) = existing {
        if !is_eot(rows, ce_at, cx.env.staging) || wrong_dur {
            let v = rows.rows().get(ce_at).ok_or(StepError::BadFrame(f.at))?.b;
            let id = stage_patch(
                &mut *cx.g,
                rows,
                mi,
                (batch, copy_val::patch(v), template),
                f,
            )?;
            let shifted_ce = ce_at + usize::from(ce_at >= mi);
            copying::renamed(rows, (shifted_ce, id), cx.env.staging).map_err(bad)?;
            return Ok((1, 1));
        }
        return attach_temp_entry(cx, f, (mi, ce_at, mv, me, batch, template), rows);
    }
    let cur = base_face(cx, &mv, me).ok_or(StepError::BadFrame(f.at))?;
    if !wrong_dur
        && mv.event_kind() == Some(K::TurnFaceUp)
        && let Some(own) =
            underlying_face_under_eot(&mut *cx.g, usize::from(ObjRef::from_u32(me).slot), me)
    {
        return attach_turn_up_eot(cx, f, (mi, me, batch, template), (own, cur), rows);
    }
    let id = stage_patch(&mut *cx.g, rows, mi, (batch, cur.2, template), f)?;
    let used = stage::payload_need(&mut *cx.g, rows, cx.env.staging)?;
    let v = copy_val::pack(cur.0, cur.1, id);
    let staged = copying::stage_record(
        &mut *cx.g,
        rows,
        mi + 2,
        (me, batch, v),
        (cx.env.staging, used),
        false,
    )
    .map_err(bad)?;
    Ok((1, 1 + usize::from(staged)))
}

fn apply_loaded<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (batch, mut cursor): (u16, usize),
    (row, value, template): (usize, u16, u16),
    coin: Option<Event>,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let mark = *rows.rows().get(row).ok_or(StepError::BadFrame(f.at))?;
    let slot = ObjRef::from_u32(mark.a).slot;
    let mi = (0..row)
        .rev()
        .find(|&i| {
            rows.rows().get(i).is_some_and(|m| {
                matches!(m.event_kind(), Some(K::ZoneMove | K::TurnFaceUp))
                    && ObjRef::from_u32(m.a).slot == slot
            })
        })
        .ok_or(StepError::BadFrame(f.at))?;
    let mv = *rows.rows().get(mi).ok_or(StepError::BadFrame(f.at))?;
    let (before_mi, added) = attach_patch(cx, f, (mi, mv, mark.a, mark.batch, template), rows)?;
    rows.result |= result::HAS_PATCH;
    let mut mark_at = row + added;
    if let Some(coin_ev) = coin {
        let bad = |e: ReplError| step_error(act::ActError::Replace(e), f);
        insert(rows, mark_at, coin_ev).map_err(bad)?;
        mark_at += 1;
    }
    let o = Off::at(G::SLOTS);
    let step = cx.read(f.at as usize + o.step(), 1) as u16;
    if rows.result & result::OWN_DEFERRED == 0 {
        let k = rows.n;
        rows.remove(mark_at);
        if step == super::super::AHEAD {
            cursor = super::turns::moved(f.pc, cursor, (mark_at, k), rows);
        }
    } else if let Some(m) = rows.ev.get_mut(mark_at) {
        *m = m
            .with_b(u32::from(m.b as u16) | u32::from(value) << 16)
            .with_flags(m.flags() | CE_ADD_MADE);
    }
    if step == super::super::CHOOSE && mi <= cursor {
        cursor += before_mi;
    }
    put_back(cx, f, rows, (batch, cursor), false)
}

/// The card, face, and parent patch of `mv` (`ZoneMove` or `TurnFaceUp`) for `me`.
fn base_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mv: &Event,
    me: u32,
) -> Option<(u16, u8, u8)> {
    let env = &mut *cx.env;
    if mv.event_kind() == Some(K::TurnFaceUp) {
        let si = usize::from(ObjRef::from_u32(me).slot);
        let up = chars::face_up(
            &*cx.g,
            &mut *cx.d,
            &env.derive.prog,
            &mut env.derive.work,
            si,
        )
        .ok()??;
        let face = copy_val::face(up.copy);
        return (face & copy_val::PROFILE == 0).then_some((
            copy_val::card(up.copy),
            face,
            copy_val::patch(up.copy),
        ));
    }
    if mv.cause == Cause::Create as u8 {
        return Some((mv.b as u16, (mv.b >> 16) as u8, own::create_patch(mv)));
    }
    let (card, face) = chapter::move_face(&mut *cx.g, env.derive.prog, mv)?;
    Some((card, face, 0))
}
