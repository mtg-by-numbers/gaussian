//! `gx-blob::canon::frames`: exhaustive visit of every object reference and
//! 16-bit link tag held in live control-stack frames (12 "Redact"; CR 400.7,
//! 402.3), including unpacked `Replace` frame rows and payloads.

use core::mem::offset_of;
use gx_state::event::emit::{
    ACTIVATE_KIND, CAST_KIND, CE_ADD_MADE, CHOOSE_KIND, GAME_KIND, MAX_SETS, PRIORITY_KIND,
    REPLACE_KIND, RESOLVE_KIND, STEP_KIND, TURN_KIND, act_kind as ak, choose_pick, frame as fr,
    record_from_bytes, record_to_bytes, set_tail, stack_word,
};
use gx_state::event::{Event, EventKind as K};
use gx_state::store::{
    ObjRef, d01_store_identity_zones as d01, d04_control_stack as d04, d05_cast_resolve as d05,
    d06_layers as d06, d07_replacement as d07, d08_triggers as d08, d09_sba as d09,
    d10_combat as d10, d15_everything_in as d15,
};
use gx_state::zone::Cause;

use super::rewrite::{is_tag_valued_link, visit_ce_record};

/// Frame kind bytes and layout constants mirrored from `gx-core::control`
/// (pinned equal by `crates/gx-scenario/tests/blob_link_tag.rs`).
pub const TRIGGER_ORDER_KIND: u8 = 8;
pub const SBA_KIND: u8 = 9;
pub const ATTACKERS_KIND: u8 = 11;
pub const BLOCKERS_KIND: u8 = 12;
pub const DAMAGE_KIND: u8 = 13;
pub const SUBGAME_KIND: u8 = 14;
pub const MELEE_KIND: u8 = 15;
pub const ACTIVATE_NO_STACK: u8 = 1;
pub const MIRACLE_CARD_OFFSET: usize = d04::FrameChoose::SIZE + 4;

macro_rules! frame_fields {
    ($($t:path: $($f:ident),* ; $($p:ident),*);+ $(;)?) => {$(
        const _: fn($t) = |r| { let $t { $($f: _,)* $($p: _,)* } = r; };
    )+};
}

frame_fields!(
    d04::FrameHeader: ; kind, flags, size, pc, below;
    d04::FrameGame: ; header, start, mull, forced, ring_n, ring_at, reserve, ring;
    d04::FrameTurn: ; header, turn_no, active, flags, taken, phase_at, choices, mains, reserve;
    d04::FrameStep: ; header, step, phase, repeat, flags, step_no, prev, sba, reserve;
    d04::FramePriority: ; header, passes, live, flags, reserve, team_passed, reserve2;
    d05::CastFrame: obj, modes; header, ability, ckind, flags, seat, cursor, n_tgt, part, mark, plan, from, face, cast_as, reserve;
    d05::CostPlan: ; pips, x, life, addl, alt, split, legs, reserve;
    d04::FrameResolve: obj; header, routine, ctl, flags, regs, iter, dead, half_dead, aux;
    d04::FrameResolveSets: ; k, collect, lki_n, capture, batch, run, hurt, pad2, dealt, set;
    d04::FrameChoose: ; header, ckind, seat, min, max, filter, dest, reg, picked, out, start, kindx, earlier, reserve;
    d09::SbaFrame: ; header, batch, step, passes, count, choice, seat;
    d07::ReplaceFrame: rows, payload; header, applied, cand, decider, step, runs, result, chosen, sub, batch, count, cursor, pay, run_first, run_len, run_applied;
    d10::FrameAttackers: ; header, seat, flags, cursor, declared, bound, mark, batch, reserve;
    d10::FrameBlockers: ; header, seat, flags, cursor, done, spare, declared, mark, batch, reserve;
    d10::FrameDamage: ; header, step, flags, cursor, left, batch, reserve;
    d15::FrameSubgame: ; header, seed, seats, depth, carry, winners, held, restarts, reserve;
);

/// Every `EventKind` is listed here so adding one fails to build until classified.
macro_rules! event_kinds {
    (a: $($a:ident),+; ab: $($ab:ident),+; pay: $($p:ident),+; other: $($o:ident),+ $(;)?) => {
        const _: fn(K) = |k| match k { $(| K::$a)+ $(| K::$ab)+ $(| K::$p)+ $(| K::$o)+ => {} };
        const ROW_A: &[K] = &[$(K::$a,)+];
        const ROW_AB: &[K] = &[$(K::$ab,)+];
        const PAY_K: &[K] = &[$(K::$p,)+];
    };
}

event_kinds!(
    a: Draw, Reveal, LookAt, Conceal, Tap, Untap, PhaseOut, PhaseIn, TurnFaceUp, TurnFaceDown,
       SetFace, Unattach, ControlChange, Designate, Undesignate, RemoveCounters, GainLife, LoseLife,
       ClearDamage, PushSpell, PopStack, CastCommitted, RemoveFromCombat, ShieldUse, TriggerPut,
       StickerPut, OwnerChange, CombatSnap, DeathtouchSeen, BandJoin, StopBlock;
    ab: Attach, AddCounters, MarkDamage, DamageDealt, PushAbility, DeclareAttacker, DeclareBlocker,
        CopyStack, ReselectAttack;
    pay: ShieldAdd, DelayedAdd, TargetLki, GroupLki, SourceLki, PendingLki, TriggerPend;
    other: ZoneMove, LinkSet, Act, StackWord, CeAdd, SetLki, Shuffle, LibraryOrder,
           LibraryRandomBottom, AddMana, SpendMana, EmptyPool, ChoiceMade, SetDecision, FramePush,
           FramePop, FrameSet, TurnBegin, StepBegin, StepEnd, PriorityTo, AddTurn, AddStep,
           SkipNext, CeEnd, DelayedEnd, LinkClear, Chance, SeatLeaves, GameOver, Restart, Tally,
           GameSetup, StickerRemove, SeatSetup, SubgameBegin, SubgameEnd, MarkerPass, MarkerDrop,
           DropTurn, ShieldEnd, SbaChecked, EmptyBatch, TailOwed, MarkOpen, MarkClose, SaveLine,
           PatchAdd, PatchRef;
);

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn map_u32(b: &mut [u8], at: usize, f: &mut impl FnMut(u32) -> u32) {
    if let Some(d) = b.get_mut(at..at + 4)
        && let Ok(raw) = <[u8; 4]>::try_from(&*d)
    {
        d.copy_from_slice(&f(u32::from_le_bytes(raw)).to_le_bytes());
    }
}

fn map_lki(b: &mut [u8], f: &mut impl FnMut(u32) -> u32) {
    map_u32(b, offset_of!(d01::Lki, old), f);
    map_u32(b, offset_of!(d01::Lki, new_ref), f);
    map_u32(b, offset_of!(d01::Lki, attached), f);
}

fn replace_layout(one: &[u8], slots_len: usize) -> Option<(usize, usize, usize, usize)> {
    use d07::ReplaceFrame as Rf;
    if one.get(fr::FLAGS).copied().unwrap_or(0) != 0 {
        return None;
    }
    let set = (slots_len / 4 / 8).next_multiple_of(4);
    let at = |f| f - 2 * (offset_of!(Rf, cand) - offset_of!(Rf, applied)) + 2 * set;
    let k = usize::from(u16_at(one, at(offset_of!(Rf, count)))?);
    let m = usize::from(*one.get(at(offset_of!(Rf, runs)))?);
    let p = usize::from(u16_at(one, at(offset_of!(Rf, pay)))?);
    let rows_off = at(offset_of!(Rf, rows));
    let run = (offset_of!(Rf, run_applied) - offset_of!(Rf, run_first)) + set;
    let pay_start = rows_off
        .checked_add(k.checked_mul(Event::SIZE)?)?
        .checked_add(m.checked_mul(run)?)?;
    let pay_end = pay_start.checked_add(p.checked_mul(2)?)?;
    (pay_end <= one.len()).then_some((rows_off, k, pay_start, pay_end))
}

fn has_ref_payload(ev: &Event) -> bool {
    ev.event_kind().is_some_and(|k| match k {
        K::CeAdd => ev.flags() & CE_ADD_MADE == 0,
        K::SetLki => ev.cause == 0,
        k => PAY_K.contains(&k),
    })
}

fn visit_replace_row(
    ev: &mut Event,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    let Some(kind) = ev.event_kind() else { return };
    match kind {
        K::ZoneMove => {
            if ev.cause != Cause::Create as u8 {
                ev.a = f(ev.a);
            }
            if ev.cause == Cause::Cease as u8 {
                ev.b = f(ev.b);
            }
        }
        K::LinkSet => {
            let (orig, link) = (ev.a, ev.b as u16);
            ev.a = f(ev.a);
            if is_tag_valued_link(link) {
                ev.b = u32::from(link) | u32::from(tag(link, orig, (ev.b >> 16) as u16)) << 16;
            }
        }
        K::Act => {
            use ak::*;
            ev.a = f(ev.a);
            if matches!(
                ev.cause,
                BECOMES_TARGET
                    | CRIME
                    | EXPLOITED
                    | PLAYER_TARGETED
                    | ACTIVATED
                    | CREWS
                    | SADDLES
                    | ENLISTS
                    | REVEALS_DRAWN
            ) {
                ev.b = f(ev.b);
            }
        }
        K::StackWord => {
            ev.a = f(ev.a);
            if (ev.c() >> 20) & 0xF == stack_word::TARGETS && ev.c() & stack_word::RELEASE == 0 {
                ev.b = f(ev.b);
            }
        }
        K::CeAdd if ev.flags() & CE_ADD_MADE != 0 => ev.a = f(ev.a),
        K::TargetLki | K::GroupLki | K::SourceLki => ev.b = f(ev.b),
        K::TriggerPend => {
            if let Some(t) = ev.b.checked_sub(1)
                && ObjRef::from_u32(t).incarnation != 0
            {
                ev.b = f(t).saturating_add(1);
            }
        }
        k if ROW_A.contains(&k) => ev.a = f(ev.a),
        k if ROW_AB.contains(&k) => (ev.a, ev.b) = (f(ev.a), f(ev.b)),
        _ => {}
    }
}

fn visit_replace_payload(ev: &Event, pay: &mut [u8], f: &mut impl FnMut(u32) -> u32) {
    use d07::Shield as S;
    use d08::{Delayed as D, Pending as P};
    let at = (ev.a as usize).saturating_mul(2);
    let pair = match ev.event_kind() {
        Some(K::CeAdd) if ev.flags() & CE_ADD_MADE == 0 => {
            if let Some(dst) = pay.get_mut(at..at + d06::CeRecord::SIZE)
                && let Ok(raw) = <&[u8; d06::CeRecord::SIZE]>::try_from(&*dst)
            {
                let mut r = record_from_bytes(raw);
                visit_ce_record(&mut r, f);
                dst.copy_from_slice(&record_to_bytes(&r));
            }
            return;
        }
        Some(K::ShieldAdd) => Some((offset_of!(S, source), offset_of!(S, recipient))),
        Some(K::DelayedAdd) if ev.cause & 1 == 0 => {
            Some((offset_of!(D, source), offset_of!(D, named)))
        }
        Some(K::TriggerPend) => Some((offset_of!(P, source), offset_of!(P, subject))),
        _ => None,
    };
    if let Some((a, b)) = pair {
        if let Some(s) = pay.get_mut(at..at + 16) {
            map_u32(s, a, f);
            map_u32(s, b, f);
        }
    } else if let Some(d) = pay.get_mut(at..at + d01::Lki::SIZE) {
        map_lki(d, f);
    }
}

/// Visits `c` of a row that waits for its routine: the object whose event it runs in place of, the slot in 16 bits and
/// the incarnation in 8 (`gx-core::replace::drawn::replaced`). Its flags say how many rows behind it name what was
/// applied to it (`gx-core::control::replace::ran`), whose `c` is no object: `names` counts those that are left.
fn visit_replaced(ev: &mut Event, names: &mut u8, f: &mut impl FnMut(u32) -> u32) {
    if ev.event_kind() != Some(K::Act) || ev.cause != ak::DRAW_ROUTINE {
        return;
    }
    if *names > 0 {
        *names -= 1;
        return;
    }
    *names = ev.flags();
    if !gx_state::mutant::on("seat-copy-keeps-the-replaced-object") {
        ev.set_c(f(ev.c()));
    }
}

fn visit_replace(
    one: &mut [u8],
    slots_len: usize,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    let Some((rows_off, k, pay_start, pay_end)) = replace_layout(one, slots_len) else {
        return;
    };
    let (head, tail) = one.split_at_mut(pay_start);
    let rows = &mut head[rows_off..rows_off + k * Event::SIZE];
    let pay = &mut tail[..pay_end - pay_start];
    let mut names = 0;
    for i in 0..k {
        let off = i * Event::SIZE;
        let Ok(raw) = <&[u8; Event::SIZE]>::try_from(&rows[off..off + Event::SIZE]) else {
            break;
        };
        let mut ev = Event::from_bytes(raw);
        let needs = has_ref_payload(&ev);
        let prev = rows[..off].as_chunks::<{ Event::SIZE }>().0;
        let dup = needs
            && prev.iter().any(|b| {
                let p = Event::from_bytes(b);
                p.kind == ev.kind && p.a == ev.a && has_ref_payload(&p)
            });
        visit_replaced(&mut ev, &mut names, f);
        visit_replace_row(&mut ev, f, tag);
        if needs && !dup {
            visit_replace_payload(&ev, pay, f);
        }
        rows[off..off + Event::SIZE].copy_from_slice(&ev.to_bytes());
    }
}

fn visit_resolve(one: &mut [u8], slots_len: usize, f: &mut impl FnMut(u32) -> u32) {
    map_u32(one, offset_of!(d04::FrameResolve, obj), f);
    let t = d04::FrameResolve::SIZE;
    let k = usize::from(one.get(t + set_tail::K).copied().unwrap_or(0)).min(MAX_SETS);
    let n = usize::from(one.get(t + set_tail::LKI_N).copied().unwrap_or(0));
    let base = t + set_tail::SETS + k * (slots_len / 8);
    for i in 0..n {
        if let Some(e) = one.get_mut(base + i * d01::Lki::SIZE..base + (i + 1) * d01::Lki::SIZE) {
            map_lki(e, f);
        }
    }
}

fn walk_frames(frames: &mut [u8], control: &d04::Control, mut on: impl FnMut(u8, &mut [u8])) {
    let used = usize::from(control.used).min(frames.len());
    let mut at = usize::from(control.top);
    for _ in 0..control.depth {
        let Some(&[kind, _, s0, s1, _, _, b0, b1]) = frames.get(at..at + fr::HEADER) else {
            break;
        };
        let size = usize::from(u16::from_le_bytes([s0, s1]));
        let below = u16::from_le_bytes([b0, b1]);
        if size < fr::HEADER || at + size > used {
            break;
        }
        if let Some(one) = frames.get_mut(at..at + size) {
            on(kind, one);
        }
        if below == fr::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
}

/// Walks live unpacked `Replace` frames: calls `on(true, 0, slot, inc)` for staged `ZoneMove` links
/// and `on(false, link, owner, tag)` for tag-valued `LinkSet` rows.
pub(super) fn replace_links_and_tags(
    frames: &mut [u8],
    control: &d04::Control,
    slots: &[d01::Slot],
    mut on: impl FnMut(bool, u16, u32, u16),
) {
    walk_frames(frames, control, |kind, one| {
        let Some((off, k, _, _)) = (kind == REPLACE_KIND)
            .then(|| replace_layout(one, slots.len()))
            .flatten()
        else {
            return;
        };
        let rows = one[off..off + k * Event::SIZE]
            .as_chunks::<{ Event::SIZE }>()
            .0;
        for raw in rows {
            let ev = Event::from_bytes(raw);
            match ev.event_kind() {
                Some(K::ZoneMove) if ev.cause == Cause::Create as u8 => {
                    if let Some(x) = slots.get(usize::from(ev.a as u16)) {
                        on(true, 0, u32::from(ev.a as u16), x.incarnation);
                    }
                }
                Some(K::ZoneMove) => {
                    let r = ObjRef::from_u32(ev.a);
                    on(true, 0, u32::from(r.slot), r.incarnation);
                }
                Some(K::LinkSet) if is_tag_valued_link(ev.b as u16) => {
                    on(false, ev.b as u16, ev.a, (ev.b >> 16) as u16);
                }
                _ => {}
            }
        }
    });
}

/// Visits every `ObjRef` and 16-bit link tag stored in any live control frame.
pub(super) fn visit_frames(
    frames: &mut [u8],
    control: &d04::Control,
    slots_len: usize,
    f: &mut impl FnMut(u32) -> u32,
    tag: &mut impl FnMut(u16, u32, u16) -> u16,
) {
    use d04::{FrameChoose as Fch, FrameResolve as Fr};
    use d05::CastFrame as Cf;
    walk_frames(frames, control, |kind, one| match kind {
        GAME_KIND | TURN_KIND | STEP_KIND | PRIORITY_KIND | TRIGGER_ORDER_KIND | SBA_KIND
        | ATTACKERS_KIND | BLOCKERS_KIND | DAMAGE_KIND | SUBGAME_KIND | MELEE_KIND => {}
        REPLACE_KIND => visit_replace(one, slots_len, f, tag),
        CAST_KIND | ACTIVATE_KIND if one.len() >= Cf::SIZE => {
            map_u32(one, offset_of!(Cf, obj), f);
            let fl = one.get(offset_of!(Cf, flags)).copied().unwrap_or(0);
            if kind == ACTIVATE_KIND && fl & ACTIVATE_NO_STACK == 0 {
                map_u32(one, offset_of!(Cf, modes), f);
            }
        }
        RESOLVE_KIND if one.len() >= Fr::SIZE => visit_resolve(one, slots_len, f),
        CHOOSE_KIND
            if one.len() >= MIRACLE_CARD_OFFSET + 4
                && one.get(offset_of!(Fch, kindx)) == Some(&choose_pick::DRAWN_KIND) =>
        {
            map_u32(one, MIRACLE_CARD_OFFSET, f);
            // The permanent that asks behind it: one whose rule or whose given miracle it is.
            map_u32(one, MIRACLE_CARD_OFFSET + 4, f);
        }
        _ => {}
    });
}
