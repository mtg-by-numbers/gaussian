//! Public incarnations in a seat's copy are renumbered per slot so no seat can
//! tell how often a public card moved while hidden (CR 402.3, 400.7; #7953;
//! docs/hld/12-state-blob.md, "Redact"), while full-state save/load and undo
//! remain byte-identical and every reference in every pool and frame moves with
//! its object.

gx_alloc::install!();

use core::mem::offset_of;

use gx_blob::StoreCodec;
use gx_blob::canon::frames::MIRACLE_CARD_OFFSET;
use gx_blob::canon::link_tag;
use gx_blob::redact::{N4, Room, cover, redact};
use gx_blob::schema::d12_state_blob::BlobHeader;
use gx_state::event::emit::{
    ACTIVATE_KIND, CAST_KIND, CHOOSE_KIND, GROUP_TAG, MODE_TAG, REPLACE_KIND, RESOLVE_KIND,
    SECRET_LINK, act_kind, ce_flag, choose_pick, dur, frame as fr, lki_row_ability,
    lki_row_attached, lki_row_attacked, lki_row_blocked_by, lki_row_blocking, lki_row_spell,
    open_mark, record_to_bytes, rollback, secret, set_tail, stack_word,
};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::facts::lki_spill_kind::{ABILITY, ATTACHED, BLOCKED_BY, BLOCKING, FACTS, SPELL};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d06_layers::{CeRecord, LkiSpill};
use gx_state::store::d07_replacement::{ReplaceFrame, Shield};
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::{n2, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = 4;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> u32 {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
        .unwrap()
        .to_u32()
}

fn copy(g: &St, seat: u8) -> Vec<u8> {
    let (mut raw, mut out) = (vec![0u8; St::MAX_BYTES], vec![0u8; St::MAX_BYTES]);
    let n = g.encode(&mut raw).unwrap();
    let k = redact(&raw[..n], seat, &mut Box::new(Room::<St>::ZERO), &mut out).unwrap();
    out.truncate(k);
    out
}

fn take(free: &mut [u32], row: usize) {
    zone::set_bit(free, row, false);
}

fn put_bytes(buf: &mut [u8], at: usize, src: &[u8]) {
    buf[at..at + src.len()].copy_from_slice(src);
}

/// Pushes a synthetic frame of `kind` and `size` onto `g`'s control stack;
/// returns its byte offset.
fn push_raw_frame(g: &mut St, kind: u8, size: usize) -> usize {
    let at = usize::from(g.control.used);
    let below = if g.control.depth == 0 {
        fr::NONE_BELOW
    } else {
        g.control.top
    };
    g.frames[at + fr::KIND] = kind;
    put_bytes(&mut g.frames, at + fr::SIZE, &(size as u16).to_le_bytes());
    put_bytes(&mut g.frames, at + fr::BELOW, &below.to_le_bytes());
    g.control.top = at as u16;
    g.control.used = (at + size) as u16;
    g.control.depth += 1;
    at
}

#[test]
fn public_card_incarnation_hides_prior_hidden_moves() {
    let build = |put_back: u16| {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let hand = pack_dest(zone::hand(0), Pos::Bottom);
        let lib = pack_dest(zone::library(0), Pos::Top);
        let gy = pack_dest(zone::graveyard(0), Pos::Top);
        em(
            &mut g,
            &mut d,
            Event::zone_move(0, 0, hand, Cause::Create).with_b(101),
        );
        em(
            &mut g,
            &mut d,
            Event::zone_move(0, 1, hand, Cause::Create).with_b(101),
        );
        let o = g.obj(put_back).unwrap().to_u32();
        let o = em(&mut g, &mut d, Event::zone_move(1, o, lib, Cause::Effect));
        em(&mut g, &mut d, Event::zone_move(2, o, hand, Cause::Effect));
        let disc = g.obj(0).unwrap().to_u32();
        em(
            &mut g,
            &mut d,
            Event::zone_move(3, disc, gy, Cause::Discard),
        );
        g
    };
    let (a, b) = (build(0), build(1));
    assert_eq!((a.slots[0].incarnation, b.slots[0].incarnation), (4, 2));
    for seat in 1..N as u8 {
        let (ca, cb) = (copy(&a, seat), copy(&b, seat));
        assert_eq!(
            ca, cb,
            "seat {seat}: public incarnation leaked hidden moves"
        );
        let mut dec = Box::new(St::EMPTY);
        dec.decode(&ca).expect("redacted copy decodes cleanly");
        assert_eq!(dec.slots[0].incarnation, 1);
    }
    // Control: `cover` alone still shows 4 vs 2.
    let covered = |g: &St| {
        let (mut raw, mut out) = (vec![0u8; St::MAX_BYTES], vec![0u8; St::MAX_BYTES]);
        let n = g.encode(&mut raw).unwrap();
        let k = cover(&N4, &raw[..n], 1, &mut out).unwrap();
        out.truncate(k);
        out
    };
    assert_ne!(covered(&a), covered(&b));
}

/// Sentinel incarnations chosen so their LE byte pairs (`0x3D 0x5A`, `0x3C 0x5A`,
/// `0x3A 0x5A`) appear nowhere in an untouched store, testing both adjacency
/// (`PREV + 1 == NOW`) and non-adjacency (`OLD + 2 == PREV`).
const SENT_OLD: u16 = 0x5A3A;
const SENT_PREV: u16 = 0x5A3C;
const SENT_NOW: u16 = 0x5A3D;
const SLOT: u16 = 5;

fn sent(inc: u16) -> u32 {
    ObjRef {
        slot: SLOT,
        incarnation: inc,
    }
    .to_u32()
}

fn populate_pools(g: &mut St) {
    let (now, prev, old) = (sent(SENT_NOW), sent(SENT_PREV), sent(SENT_OLD));
    g.slots[usize::from(SLOT)].incarnation = SENT_NOW;
    g.slots[6].attached = now;
    g.slots[7].stack_source = now;
    g.slots[7].cast_flags = gx_state::event::push_ability::ACTIVATED;
    g.slots[7].choice_at = stack_word::at(0, 1);
    take(&mut g.choices_free, 0);
    g.choices[0] = now;
    // Modal activated ability and divided activated ability must stay untouched.
    g.slots[8].stack_source = prev;
    g.slots[8].cast_flags = gx_state::event::push_ability::ACTIVATED;
    g.slots[8].choice_at = stack_word::at(1, 1);
    take(&mut g.choices_free, 1);
    g.choices[1] = MODE_TAG | 0x0005;
    g.slots[9].stack_source = old;
    g.slots[9].cast_flags = gx_state::event::push_ability::ACTIVATED;
    g.slots[9].choice_at = stack_word::at(2, 2);
    take(&mut g.choices_free, 2);
    take(&mut g.choices_free, 3);
    g.choices[2] = GROUP_TAG | 0x0005;
    g.choices[3] = u32::from(SLOT) | (u32::from(SENT_NOW) << 16);

    take(&mut g.lki_free, 0);
    g.lki[0] = Lki {
        old,
        new_ref: now,
        from: zone::battlefield(N),
        to: zone::graveyard(0),
        attached: prev,
        refs: 1,
        ..Lki::ZERO
    };
    let sp_at = offset_of!(gx_state::store::d06_layers::ChEntry, spill);
    g.lki[0].chars_copy[sp_at..sp_at + 2].copy_from_slice(&1u16.to_le_bytes());
    let half = |w: u32| [w as u16, (w >> 16) as u16];
    let mk = |next, kind, count, w: [u32; 3]| {
        let [[a, b], [c, d], [e, f]] = w.map(half);
        LkiSpill {
            next,
            kind,
            count,
            items: [a, b, c, d, e, f],
        }
    };
    g.lki_spill[0] = mk(1, FACTS, 4, [0, 0, now + 1]);
    g.lki_spill[1] = mk(2, ABILITY, 5, [now, 0, 0]);
    g.lki_spill[2] = mk(3, SPELL, 3, [0, (1 << 22) | (1 << 27), prev]);
    g.lki_spill[3] = mk(4, SPELL, 1, [now, 0, 0]);
    g.lki_spill[4] = mk(5, ATTACHED, 1, [now, 0, 0]);
    g.lki_spill[5] = mk(6, BLOCKING, 1, [prev, 0, 0]);
    g.lki_spill[6] = mk(zone::END, BLOCKED_BY, 1, [old, 0, 0]);
    g.lki_spill_pool.used = 7;
    g.lki_spill_pool.free = 7;

    take(&mut g.pending_free, 0);
    (g.pending[0].source, g.pending[0].subject) = (now, prev);
    take(&mut g.delayed_free, 0);
    (g.delayed[0].source, g.delayed[0].named) = (now, old);
    take(&mut g.trig_free, 0);
    g.trig_records[0].source = now;
    take(&mut g.shields_free, 0);
    (g.shields[0].source, g.shields[0].recipient) = (now, prev);
    take(&mut g.ce_free, 0);
    g.ce[0] = CeRecord {
        src: now,
        scope: prev,
        until: old,
        dur_kind: dur::WHILE_ON_BATTLEFIELD,
        bits_controller: ce_flag::RULES << 4,
        regs: [now as u16 as i16, (now >> 16) as u16 as i16, 0],
        ..CeRecord::ZERO
    };
    // Non-ObjRef `until` (`WHILE_COUNTER`) must remain untouched.
    take(&mut g.ce_free, 1);
    g.ce[1] = CeRecord {
        src: now,
        scope: 0,
        until: sent(SENT_NOW),
        dur_kind: dur::WHILE_COUNTER,
        ..CeRecord::ZERO
    };
    g.combatants[0].obj = now;
    g.combatants[0].target = prev;
    g.combatants[0].declared_target = old;
    take(&mut g.targets_free, 0);
    g.targets[0] = ObjRef::from_u32(now);
    for (row, obj) in [(0, now), (1, prev), (2, old)] {
        take(&mut g.links_free, row);
        g.links[row].owner = obj;
        g.links[row].link = 1;
        g.links[row].value = link_tag(obj);
    }
    // Tag-valued `CREATED_WITH` (0x7FC4) and non-tag `SECRET_LINK` added since 002291ae84.
    take(&mut g.links_free, 3);
    g.links[3].owner = now;
    g.links[3].link = 0x7FC4;
    g.links[3].value = link_tag(prev);
    take(&mut g.links_free, 4);
    g.links[4].owner = now;
    g.links[4].link = SECRET_LINK;
    g.links[4].value = secret::row(1, 1, 42).unwrap();
    take(&mut g.piles_free, 0);
    g.piles[0].obj = now;
    take(&mut g.stickers_free, 0);
    g.stickers[0].obj = now;
}

fn populate_frames(g: &mut St) -> [usize; 5] {
    let (now, prev, old) = (sent(SENT_NOW), sent(SENT_PREV), sent(SENT_OLD));
    // 1. CastFrame
    let f_cast = push_raw_frame(g, CAST_KIND, CastFrame::SIZE);
    put_bytes(
        &mut g.frames,
        f_cast + offset_of!(CastFrame, obj),
        &now.to_le_bytes(),
    );

    // 2. Activate frame (stack ability: flags & NO_STACK == 0)
    let f_act = push_raw_frame(g, ACTIVATE_KIND, CastFrame::SIZE);
    put_bytes(
        &mut g.frames,
        f_act + offset_of!(CastFrame, obj),
        &now.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        f_act + offset_of!(CastFrame, modes),
        &prev.to_le_bytes(),
    );

    // 3. Resolve frame with 1 target LKI tail entry (k = 0 sets, lki_n = 1)
    let r_size = (FrameResolve::SIZE + set_tail::SETS + Lki::SIZE).next_multiple_of(8);
    let f_res = push_raw_frame(g, RESOLVE_KIND, r_size);
    put_bytes(
        &mut g.frames,
        f_res + offset_of!(FrameResolve, obj),
        &now.to_le_bytes(),
    );
    g.frames[f_res + FrameResolve::SIZE + set_tail::LKI_N] = 1;
    let lki_at = f_res + FrameResolve::SIZE + set_tail::SETS;
    put_bytes(
        &mut g.frames,
        lki_at + offset_of!(Lki, old),
        &old.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        lki_at + offset_of!(Lki, new_ref),
        &now.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        lki_at + offset_of!(Lki, attached),
        &prev.to_le_bytes(),
    );

    // 4. Replace frame (unpacked) with staged rows + CeAdd, ShieldAdd, DelayedAdd, TargetLki payloads
    let drawn = offset_of!(ReplaceFrame, cand) - offset_of!(ReplaceFrame, applied);
    let set = (n4::S / 4 / 8).next_multiple_of(4);
    let off = |field: usize| field - 2 * drawn + 2 * set;
    let rows_at = off(offset_of!(ReplaceFrame, rows));
    let ce = CeRecord {
        src: now,
        scope: prev,
        until: old,
        ts: 1,
        dur_kind: dur::WHILE_ON_BATTLEFIELD,
        bits_controller: ce_flag::RULES << 4,
        regs: [now as u16 as i16, (now >> 16) as u16 as i16, 0],
        ..CeRecord::ZERO
    };
    let pay_words = (CeRecord::SIZE + Shield::SIZE + Delayed::SIZE + Lki::SIZE) / 2;
    let ce_w = 0u32;
    let sh_w = (CeRecord::SIZE / 2) as u32;
    let dl_w = sh_w + (Shield::SIZE / 2) as u32;
    let lk_w = dl_w + (Delayed::SIZE / 2) as u32;
    let staged = [
        Event::zone_move(
            1,
            now,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        ),
        Event::new(K::Attach, 1).with_a(now).with_b(prev),
        Event::new(K::LinkSet, 1)
            .with_a(now)
            .with_b(1 | u32::from(link_tag(old)) << 16),
        Event::new(K::Act, 1)
            .with_cause(act_kind::BECOMES_TARGET)
            .with_a(now)
            .with_b(prev),
        Event::new(K::StackWord, 1)
            .with_a(now)
            .with_b(old)
            .with_c(stack_word::c(stack_word::TARGETS, 0, 1)),
        Event::new(K::CeAdd, 1).with_a(ce_w),
        Event::new(K::ShieldAdd, 1).with_a(sh_w),
        Event::new(K::DelayedAdd, 1).with_a(dl_w),
        Event::new(K::TargetLki, 1).with_a(lk_w).with_b(now),
    ];
    let rep_size = (rows_at + 16 * staged.len() + 2 * pay_words).next_multiple_of(8);
    let f_rep = push_raw_frame(g, REPLACE_KIND, rep_size);
    put_bytes(
        &mut g.frames,
        f_rep + off(offset_of!(ReplaceFrame, count)),
        &(staged.len() as u16).to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        f_rep + off(offset_of!(ReplaceFrame, pay)),
        &(pay_words as u16).to_le_bytes(),
    );
    for (i, ev) in staged.iter().enumerate() {
        put_bytes(&mut g.frames, f_rep + rows_at + 16 * i, &ev.to_bytes());
    }
    let pay_at = f_rep + rows_at + 16 * staged.len();
    put_bytes(
        &mut g.frames,
        pay_at + 2 * ce_w as usize,
        &record_to_bytes(&ce),
    );
    put_bytes(
        &mut g.frames,
        pay_at + 2 * sh_w as usize + offset_of!(Shield, source),
        &now.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        pay_at + 2 * sh_w as usize + offset_of!(Shield, recipient),
        &prev.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        pay_at + 2 * dl_w as usize + offset_of!(Delayed, source),
        &now.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        pay_at + 2 * dl_w as usize + offset_of!(Delayed, named),
        &old.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        pay_at + 2 * lk_w as usize + offset_of!(Lki, old),
        &old.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        pay_at + 2 * lk_w as usize + offset_of!(Lki, new_ref),
        &now.to_le_bytes(),
    );
    put_bytes(
        &mut g.frames,
        pay_at + 2 * lk_w as usize + offset_of!(Lki, attached),
        &prev.to_le_bytes(),
    );

    // 5. Choose miracle frame on top, asked of seat 0 so `blank_drawn` keeps it for seat 0.
    let f_ch = push_raw_frame(g, CHOOSE_KIND, (FrameChoose::SIZE + 8).next_multiple_of(8));
    g.frames[f_ch + offset_of!(FrameChoose, kindx)] = choose_pick::DRAWN_KIND;
    put_bytes(
        &mut g.frames,
        f_ch + MIRACLE_CARD_OFFSET,
        &now.to_le_bytes(),
    );
    g.control.seat = 0;
    g.control.answerer = 0;
    [f_cast, f_act, f_res, f_rep, f_ch]
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// Exhaustiveness / sentinel-mutation check: every reference kind across every
/// store pool and every control-stack frame holds a unique sentinel incarnation.
/// After `redact`, every reference resolves to the renumbered object (preserving
/// adjacency and non-adjacency), and a raw-byte scan of the entire redacted blob
/// finds ZERO occurrences of any sentinel incarnation's bytes (except the two
/// intentional non-ObjRef controls, which we clear before scanning).
#[test]
fn every_reference_kind_is_renumbered_and_sentinel_bytes_disappear() {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
    for slot in 5..10u32 {
        em(
            &mut g,
            &mut d,
            Event::zone_move(0, slot, bf, Cause::Create).with_b(500 + slot),
        );
    }
    populate_pools(&mut g);
    let [f_cast, f_act, f_res, f_rep, f_ch] = populate_frames(&mut g);

    let blob = copy(&g, 0);
    let mut back = Box::new(St::EMPTY);
    back.decode_view(&blob).expect("redacted L1 view decodes");

    // Expected mapping: SENT_OLD (0x5A3A) -> 1, SENT_PREV (0x5A3C) -> 3, SENT_NOW (0x5A3D) -> 4
    // (pending[0].subject = SENT_PREV is publicly linked to live slots[SLOT] = SENT_NOW).
    let (m_old, m_prev, m_now) = (sent(1), sent(3), sent(4));
    assert_eq!(back.slots[usize::from(SLOT)].incarnation, 4);
    assert_eq!(back.slots[6].attached, m_now);
    assert_eq!(back.slots[7].stack_source, m_now);
    assert_eq!(back.choices[0], m_now);
    assert_eq!(back.choices[1], MODE_TAG | 0x0005, "MODE_TAG untouched");
    assert_eq!(back.choices[2], GROUP_TAG | 0x0005, "GROUP_TAG untouched");
    assert_eq!(
        back.choices[3],
        u32::from(SLOT) | (u32::from(SENT_NOW) << 16),
        "divided share untouched"
    );
    assert_eq!(
        back.ce[1].until,
        sent(SENT_NOW),
        "WHILE_COUNTER until untouched"
    );

    assert_eq!(
        (back.lki[0].old, back.lki[0].new_ref, back.lki[0].attached),
        (m_old, m_now, m_prev)
    );
    assert_eq!(lki_row_attacked(&back.lki[0], &back.lki_spill), Some(m_now));
    assert_eq!(
        lki_row_ability(&back.lki[0], &back.lki_spill)
            .unwrap()
            .source,
        m_now
    );
    let sp = lki_row_spell(&back.lki[0], &back.lki_spill).unwrap();
    assert_eq!((sp.choices()[0], sp.targets()[0]), (m_prev, m_now));
    assert_eq!(lki_row_attached(&back.lki[0], &back.lki_spill).0[0], m_now);
    assert_eq!(lki_row_blocking(&back.lki[0], &back.lki_spill).0[0], m_prev);
    assert_eq!(
        lki_row_blocked_by(&back.lki[0], &back.lki_spill).next(),
        Some(m_old)
    );
    assert_eq!(
        (back.pending[0].source, back.pending[0].subject),
        (m_now, m_prev)
    );
    assert_eq!(
        (back.delayed[0].source, back.delayed[0].named),
        (m_now, m_old)
    );
    assert_eq!(back.trig_records[0].source, m_now);
    assert_eq!(
        (back.shields[0].source, back.shields[0].recipient),
        (m_now, m_prev)
    );
    assert_eq!(
        (back.ce[0].src, back.ce[0].scope, back.ce[0].until),
        (m_now, m_prev, m_old)
    );
    let excl = u32::from(back.ce[0].regs[0] as u16) | u32::from(back.ce[0].regs[1] as u16) << 16;
    assert_eq!(excl, m_now);
    assert_eq!(
        (
            back.combatants[0].obj,
            back.combatants[0].target,
            back.combatants[0].declared_target
        ),
        (m_now, m_prev, m_old)
    );
    assert_eq!(back.targets[0].to_u32(), m_now);
    for (row, want) in [(0, m_now), (1, m_prev), (2, m_old)] {
        assert_eq!(back.links[row].owner, want, "link owner row {row}");
        assert_eq!(back.links[row].value, link_tag(want), "link tag row {row}");
    }
    assert_eq!(back.links[3].owner, m_now, "CREATED_WITH owner");
    assert_eq!(back.links[3].value, link_tag(m_prev), "CREATED_WITH tag");
    assert_eq!(back.links[4].owner, m_now, "SECRET_LINK owner");
    assert_eq!(
        back.links[4].value,
        secret::covered(secret::row(1, 1, 42).unwrap()),
        "SECRET_LINK answer redacted"
    );
    assert_eq!(back.piles[0].obj, m_now);
    assert_eq!(back.stickers[0].obj, m_now);

    // Frames:
    assert_eq!(
        u32_at(&back.frames, f_cast + offset_of!(CastFrame, obj)),
        m_now
    );
    assert_eq!(
        u32_at(&back.frames, f_act + offset_of!(CastFrame, obj)),
        m_now
    );
    assert_eq!(
        u32_at(&back.frames, f_act + offset_of!(CastFrame, modes)),
        m_prev
    );
    assert_eq!(
        u32_at(&back.frames, f_res + offset_of!(FrameResolve, obj)),
        m_now
    );
    let lki_at = f_res + FrameResolve::SIZE + set_tail::SETS;
    assert_eq!(u32_at(&back.frames, lki_at + offset_of!(Lki, old)), m_old);
    assert_eq!(
        u32_at(&back.frames, lki_at + offset_of!(Lki, new_ref)),
        m_now
    );
    assert_eq!(
        u32_at(&back.frames, lki_at + offset_of!(Lki, attached)),
        m_prev
    );
    // Replace frame (unpacked): rows and payloads are renumbered in place, not blanked.
    let drawn = offset_of!(ReplaceFrame, cand) - offset_of!(ReplaceFrame, applied);
    let set = (n4::S / 4 / 8).next_multiple_of(4);
    let off = |field: usize| field - 2 * drawn + 2 * set;
    let rows_at = f_rep + off(offset_of!(ReplaceFrame, rows));
    let ev_at = |idx: usize| {
        Event::from_bytes(
            back.frames[rows_at + 16 * idx..rows_at + 16 * (idx + 1)]
                .try_into()
                .unwrap(),
        )
    };
    assert_eq!(ev_at(0).a, m_now, "Replace ZoneMove.a");
    assert_eq!((ev_at(1).a, ev_at(1).b), (m_now, m_prev), "Replace Attach");
    assert_eq!(
        (ev_at(2).a, (ev_at(2).b >> 16) as u16),
        (m_now, link_tag(m_old)),
        "Replace LinkSet"
    );
    assert_eq!((ev_at(3).a, ev_at(3).b), (m_now, m_prev), "Replace Act");
    assert_eq!(
        (ev_at(4).a, ev_at(4).b),
        (m_now, m_old),
        "Replace StackWord TARGETS"
    );
    assert_eq!(ev_at(8).b, m_now, "Replace TargetLki.b");
    let pay_at = rows_at + 16 * 9;
    let ce_back = gx_state::event::emit::record_from_bytes(
        back.frames[pay_at..pay_at + CeRecord::SIZE]
            .try_into()
            .unwrap(),
    );
    assert_eq!(
        (ce_back.src, ce_back.scope, ce_back.until),
        (m_now, m_prev, m_old),
        "Replace CeAdd payload"
    );
    let sh_at = pay_at + CeRecord::SIZE;
    assert_eq!(
        (
            u32_at(&back.frames, sh_at + offset_of!(Shield, source)),
            u32_at(&back.frames, sh_at + offset_of!(Shield, recipient)),
        ),
        (m_now, m_prev),
        "Replace ShieldAdd payload"
    );
    let dl_at = sh_at + Shield::SIZE;
    assert_eq!(
        (
            u32_at(&back.frames, dl_at + offset_of!(Delayed, source)),
            u32_at(&back.frames, dl_at + offset_of!(Delayed, named)),
        ),
        (m_now, m_old),
        "Replace DelayedAdd payload"
    );
    let lk_at = dl_at + Delayed::SIZE;
    assert_eq!(
        (
            u32_at(&back.frames, lk_at + offset_of!(Lki, old)),
            u32_at(&back.frames, lk_at + offset_of!(Lki, new_ref)),
            u32_at(&back.frames, lk_at + offset_of!(Lki, attached)),
        ),
        (m_old, m_now, m_prev),
        "Replace TargetLki payload"
    );

    assert_eq!(u32_at(&back.frames, f_ch + MIRACLE_CARD_OFFSET), m_now);
    assert_ne!(
        back.control.flags & gx_state::event::emit::REDACTED_RESOLVE,
        0,
        "Resolve sets REDACTED_RESOLVE"
    );

    // Public Cast / Activate / Replace / Choose miracle frames without Resolve stay playable (`decode` ok).
    let (mut gp, mut dp) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    em(
        &mut gp,
        &mut dp,
        Event::zone_move(0, u32::from(SLOT), bf, Cause::Create).with_b(505),
    );
    gp.slots[usize::from(SLOT)].incarnation = SENT_NOW;
    let pc = push_raw_frame(&mut gp, CAST_KIND, CastFrame::SIZE);
    put_bytes(
        &mut gp.frames,
        pc + offset_of!(CastFrame, obj),
        &sent(SENT_NOW).to_le_bytes(),
    );
    let pa = push_raw_frame(&mut gp, ACTIVATE_KIND, CastFrame::SIZE);
    put_bytes(
        &mut gp.frames,
        pa + offset_of!(CastFrame, obj),
        &sent(SENT_NOW).to_le_bytes(),
    );
    put_bytes(
        &mut gp.frames,
        pa + offset_of!(CastFrame, modes),
        &sent(SENT_PREV).to_le_bytes(),
    );
    let pr_rows = off(offset_of!(ReplaceFrame, rows));
    let pr = push_raw_frame(&mut gp, REPLACE_KIND, (pr_rows + 16).next_multiple_of(8));
    put_bytes(
        &mut gp.frames,
        pr + off(offset_of!(ReplaceFrame, count)),
        &1u16.to_le_bytes(),
    );
    let mv = Event::zone_move(1, sent(SENT_NOW), pack_dest(zone::graveyard(0), Pos::Top), Cause::Destroy);
    put_bytes(&mut gp.frames, pr + pr_rows, &mv.to_bytes());
    let pm = push_raw_frame(
        &mut gp,
        CHOOSE_KIND,
        (FrameChoose::SIZE + 8).next_multiple_of(8),
    );
    gp.frames[pm + offset_of!(FrameChoose, kindx)] = choose_pick::DRAWN_KIND;
    put_bytes(
        &mut gp.frames,
        pm + MIRACLE_CARD_OFFSET,
        &sent(SENT_NOW).to_le_bytes(),
    );
    (gp.control.seat, gp.control.answerer) = (0, 0);
    let mut playable = Box::new(St::EMPTY);
    playable
        .decode(&copy(&gp, 0))
        .expect("public Cast/Activate/Replace/miracle copy decodes without REDACTED_RESOLVE");
    assert_eq!(
        u32_at(&playable.frames, pc + offset_of!(CastFrame, obj)),
        sent(2)
    );
    assert_eq!(
        u32_at(&playable.frames, pa + offset_of!(CastFrame, modes)),
        sent(1)
    );
    assert_eq!(
        Event::from_bytes(
            playable.frames[pr + pr_rows..pr + pr_rows + 16]
                .try_into()
                .unwrap()
        )
        .a,
        sent(2)
    );
    assert_eq!(u32_at(&playable.frames, pm + MIRACLE_CARD_OFFSET), sent(2));

    // Raw-byte scan: clear the two non-ObjRef controls and re-encode, then assert
    // ZERO occurrences of any sentinel's LE bytes anywhere in the entire blob body!
    back.choices[3] = 0;
    back.ce[1].until = 0;
    let mut clean = vec![0u8; St::MAX_BYTES];
    let n = back.encode(&mut clean).unwrap();
    let body = &clean[BlobHeader::SIZE..n];
    for (name, sentinel) in [
        ("SENT_NOW", SENT_NOW),
        ("SENT_PREV", SENT_PREV),
        ("SENT_OLD", SENT_OLD),
    ] {
        let needle = sentinel.to_le_bytes();
        let hits: Vec<usize> = body
            .windows(2)
            .enumerate()
            .filter_map(|(i, w)| (w == needle).then_some(i))
            .collect();
        assert!(
            hits.is_empty(),
            "{name} ({sentinel:#06X}) leaked raw bytes at blob body offsets {hits:?} (f_rep={f_rep})"
        );
    }

    // Idempotency: redacting the redacted blob again gives identical bytes.
    let mut twice = vec![0u8; St::MAX_BYTES];
    let k2 = redact(&blob, 0, &mut Box::new(Room::<St>::ZERO), &mut twice).unwrap();
    assert_eq!(&blob[..], &twice[..k2], "redact must be idempotent");
}

/// Public incarnations must not leak through colour refinement into face-down
/// card numbering (`canon::key::key0` reads public slots' incarnations).
#[test]
fn face_down_colour_refinement_does_not_leak_public_incarnation() {
    let build = |bounce_first: bool| {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let hand0 = pack_dest(zone::hand(0), Pos::Bottom);
        let lib0 = pack_dest(zone::library(0), Pos::Top);
        let hand3 = pack_dest(zone::hand(3), Pos::Bottom);
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        for slot in [0u32, 3] {
            em(
                &mut g,
                &mut d,
                Event::zone_move(0, slot, hand0, Cause::Create).with_b(101),
            );
        }
        let bounced = if bounce_first { 0u16 } else { 3u16 };
        for _ in 0..2 {
            let o = g.obj(bounced).unwrap().to_u32();
            let o = em(&mut g, &mut d, Event::zone_move(1, o, lib0, Cause::Effect));
            em(&mut g, &mut d, Event::zone_move(2, o, hand0, Cause::Effect));
        }
        let o0 = g.obj(0).unwrap().to_u32();
        let p0 = em(&mut g, &mut d, Event::zone_move(3, o0, bf, Cause::Effect));
        let o3 = g.obj(3).unwrap().to_u32();
        let p3 = em(&mut g, &mut d, Event::zone_move(3, o3, bf, Cause::Effect));
        g.slots[3].timestamp = g.slots[0].timestamp;
        for slot in 1..=2u32 {
            em(
                &mut g,
                &mut d,
                Event::zone_move(0, slot, hand3, Cause::Create).with_b((200 + slot) | (3 << 24)),
            );
            let o = g.obj(slot as u16).unwrap().to_u32();
            let o = em(&mut g, &mut d, Event::zone_move(4, o, bf, Cause::Effect));
            em(&mut g, &mut d, Event::new(K::TurnFaceDown, 4).with_a(o));
        }
        g.slots[2].timestamp = g.slots[1].timestamp;
        let (d1, d2) = (g.obj(1).unwrap().to_u32(), g.obj(2).unwrap().to_u32());
        em(
            &mut g,
            &mut d,
            Event::new(K::Attach, 5).with_a(p0).with_b(d1),
        );
        em(
            &mut g,
            &mut d,
            Event::new(K::Attach, 5).with_a(p3).with_b(d2),
        );
        g
    };
    let (a, b) = (build(true), build(false));
    assert_eq!((a.slots[0].incarnation, a.slots[3].incarnation), (6, 2));
    assert_eq!((b.slots[0].incarnation, b.slots[3].incarnation), (2, 6));
    assert_eq!(
        copy(&a, 1),
        copy(&b, 1),
        "seat 1 must not see public inc via face-down order"
    );
}

/// Full-state save/load and undo must be completely unaffected and byte-identical.
#[test]
fn full_state_save_load_and_undo_are_byte_identical() {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let hand = pack_dest(zone::hand(0), Pos::Bottom);
    let lib = pack_dest(zone::library(0), Pos::Top);
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 0, hand, Cause::Create).with_b(101),
    );
    let mut before = vec![0u8; St::MAX_BYTES];
    let n0 = g.encode(&mut before).unwrap();
    before.truncate(n0);

    let mark = open_mark::<Undo, (), St>(&mut *g, &()).unwrap();
    let o = g.obj(0).unwrap().to_u32();
    let o = emit::<Undo, (), St>(
        &mut *g,
        &mut *d,
        &mut (),
        &Event::zone_move(1, o, lib, Cause::Effect),
        &[],
    )
    .unwrap()
    .to_u32();
    let o = emit::<Undo, (), St>(
        &mut *g,
        &mut *d,
        &mut (),
        &Event::zone_move(2, o, hand, Cause::Effect),
        &[],
    )
    .unwrap()
    .to_u32();
    emit::<Undo, (), St>(
        &mut *g,
        &mut *d,
        &mut (),
        &Event::zone_move(3, o, gy, Cause::Discard),
        &[],
    )
    .unwrap();
    assert_eq!(g.slots[0].incarnation, 4);

    // Full save/load keeps the true incarnation (4) byte-for-byte.
    let (mut saved, mut resaved) = (vec![0u8; St::MAX_BYTES], vec![0u8; St::MAX_BYTES]);
    let n1 = g.encode(&mut saved).unwrap();
    let mut loaded = Box::new(St::EMPTY);
    loaded.decode(&saved[..n1]).unwrap();
    assert_eq!(loaded.slots[0].incarnation, 4);
    let n2 = loaded.encode(&mut resaved).unwrap();
    assert_eq!(&saved[..n1], &resaved[..n2]);

    // Rollback restores the pre-mark full store byte-for-byte.
    rollback::<Undo, (), St>(&mut *g, &mut *d, &mut (), mark, &mut [], &[]).unwrap();
    let mut after = vec![0u8; St::MAX_BYTES];
    let n3 = g.encode(&mut after).unwrap();
    assert_eq!(&before[..], &after[..n3]);
}

/// Public incarnation renumbering is idempotent across n2, n4, and n8 layouts.
#[test]
fn public_incarnation_renumbering_works_across_all_layouts() {
    macro_rules! check {
        ($m:ident) => {{
            fn run() {
                let mut g = Box::new($m::Store::EMPTY);
                let mut d = Box::new($m::Derived::ZERO);
                let hand = pack_dest(zone::hand(0), Pos::Bottom);
                let lib = pack_dest(zone::library(0), Pos::Top);
                let gy = pack_dest(zone::graveyard(0), Pos::Top);
                emit::<NoJournal, (), $m::Store>(
                    &mut g,
                    &mut d,
                    &mut (),
                    &Event::zone_move(0, 0, hand, Cause::Create).with_b(101),
                    &[],
                )
                .unwrap();
                let o = g.obj(0).unwrap().to_u32();
                let o = emit::<NoJournal, (), $m::Store>(
                    &mut g,
                    &mut d,
                    &mut (),
                    &Event::zone_move(1, o, lib, Cause::Effect),
                    &[],
                )
                .unwrap()
                .to_u32();
                let o = emit::<NoJournal, (), $m::Store>(
                    &mut g,
                    &mut d,
                    &mut (),
                    &Event::zone_move(2, o, hand, Cause::Effect),
                    &[],
                )
                .unwrap()
                .to_u32();
                emit::<NoJournal, (), $m::Store>(
                    &mut g,
                    &mut d,
                    &mut (),
                    &Event::zone_move(3, o, gy, Cause::Discard),
                    &[],
                )
                .unwrap();
                let mut raw = vec![0u8; <$m::Store as StoreCodec>::MAX_BYTES];
                let len = g.encode(&mut raw).unwrap();
                let (mut once, mut twice) = (vec![0u8; len], vec![0u8; len]);
                let mut room = Box::new(Room::<$m::Store>::ZERO);
                let k1 = redact(&raw[..len], 1, &mut room, &mut once).unwrap();
                let k2 = redact(&once[..k1], 1, &mut room, &mut twice).unwrap();
                assert_eq!(&once[..k1], &twice[..k2], stringify!($m));
                let mut dec = Box::new($m::Store::EMPTY);
                dec.decode(&once[..k1]).unwrap();
                assert_eq!(dec.slots[0].incarnation, 1, stringify!($m));
            }
            run();
        }};
    }
    check!(n2);
    check!(n4);
    check!(n8);
}

/// Sneak spell choice word holds `target + 1` (CR 702.190b): an object target is
/// renumbered while a seat target (incarnation 0) stays unchanged.
#[test]
fn sneak_spell_choice_word_is_renumbered_for_objects_and_kept_for_seats() {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
    let stack = pack_dest(zone::stack(N), Pos::Top);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 5, bf, Cause::Create).with_b(505),
    );
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 6, stack, Cause::Create).with_b(506),
    );
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 7, stack, Cause::Create).with_b(507),
    );
    g.slots[5].incarnation = SENT_NOW;
    let walker = sent(SENT_NOW);
    let sneak_fact = gx_state::facts::put(0, gx_state::facts::ALT, gx_blob::canon::SNEAK_ALT_COST);
    g.facts[6] = sneak_fact;
    g.slots[6].choice_at = stack_word::at(0, 1);
    take(&mut g.choices_free, 0);
    g.choices[0] = walker + 1;
    // Seat 2 target: `2 + 1 = 3` (incarnation 0) must stay `3`.
    g.facts[7] = sneak_fact;
    g.slots[7].choice_at = stack_word::at(1, 1);
    take(&mut g.choices_free, 1);
    g.choices[1] = 3;

    let mut back = Box::new(St::EMPTY);
    back.decode(&copy(&g, 0)).expect("sneak copy decodes");
    assert_eq!(back.slots[5].incarnation, 1);
    assert_eq!(back.choices[0], sent(1) + 1);
    assert_eq!(back.choices[1], 3);
}

/// Slot 0 at incarnation 16 has 16-bit link tag `0x0000`, which must be
/// renumbered rather than ignored as "no tag", while a hidden owner's blanked
/// link value stays `0`.
#[test]
fn slot_zero_incarnation_sixteen_link_tag_is_renumbered() {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
    let exile = pack_dest(zone::exile(N), Pos::Top);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 0, bf, Cause::Create).with_b(500),
    );
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 1, exile, Cause::Create).with_b(501),
    );
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 2, exile, Cause::Create).with_b(502),
    );
    g.slots[0].incarnation = 16;
    g.slots[2].known = 1; // hidden from seats 1..4
    let exiler = ObjRef {
        slot: 0,
        incarnation: 16,
    }
    .to_u32();
    assert_eq!(link_tag(exiler), 0);
    take(&mut g.links_free, 0);
    g.links[0].owner = g.obj(1).unwrap().to_u32();
    g.links[0].link = 1;
    g.links[0].value = link_tag(exiler);
    take(&mut g.links_free, 1);
    g.links[1].owner = g.obj(2).unwrap().to_u32();
    g.links[1].link = 1;
    g.links[1].value = link_tag(exiler);

    let mut back = Box::new(St::EMPTY);
    back.decode(&copy(&g, 1)).expect("slot 0 inc 16 decodes");
    assert_eq!(back.slots[0].incarnation, 1);
    assert_eq!(
        back.links[0].value,
        link_tag(
            ObjRef {
                slot: 0,
                incarnation: 1
            }
            .to_u32()
        )
    );
    assert_eq!(
        back.links[1].value, 0,
        "hidden owner's blanked link stays 0"
    );
}
