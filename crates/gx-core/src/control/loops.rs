//! `gx-core::control::loops`: a loop of mandatory actions ends the game in a
//! draw (CR 104.4b, 733.4; the draw itself is 104.4a).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md) "Loop detection".
//!
//! The `Game` frame's `forced` counts `Resolve` pops since the last real
//! choice ([`on_resolve`]); a pass or a one-option answer is no choice, any
//! other clears it ([`on_answer`]; a "may" is a choice). At 16 the detector
//! is armed: each priority grant after a resolution ([`check`]) hashes the
//! canonical state ([`fingerprint`], FNV-1a over 64-bit words; this crate has
//! no store digest to reuse) into the frame's ring of 8; a value equal at
//! distance `d` and `2d` back is a loop with no choice in it. No allocation.

use core::mem::offset_of;

use gx_prog::spell::tally::Clamp;
use gx_state::event::emit::{Regions, SECRET_LINK, frame, secret};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::{FrameGame, FrameTurn};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, END};

use super::game::{act_error, pc};
use super::{Ctx, Decision, DecisionKind, FrameKind, GameStore, StepError};
use crate::legal::{class, class_of};

/// Resolves without a real choice after which the detector is armed.
const ARM: u64 = 16;
const FORCED: usize = offset_of!(FrameGame, forced);
const RING_N: usize = offset_of!(FrameGame, ring_n);
const RING: usize = offset_of!(FrameGame, ring);
const CHOICES: usize = offset_of!(FrameTurn, choices);
// `forced`, `ring_n` and `ring_at` are one 4-byte run: one read, one write.
const _: () = assert!(RING_N == FORCED + 2 && offset_of!(FrameGame, ring_at) == FORCED + 3);

/// Whether the base frame is a `Game` at `PLAYING` (other bases have other bytes).
fn base_plays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    cx.read(frame::KIND, 1) == FrameKind::Game as u64
        && cx.read(frame::PC, 2) == u64::from(pc::PLAYING)
}

/// A `Resolve` frame popped (CR 608.2): one more resolution without a choice,
/// once turns have begun (the mulligans keep their bytes in the same frame).
pub fn on_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let n = cx.read(FORCED, 2);
    if n < ARM && base_plays(cx) {
        cx.set(FORCED, 2, n + 1)?;
    }
    Ok(())
}

/// Whether answering `dec` with `code` is a real choice: more than one option
/// and no priority pass (CR 104.4b, 733.3).
#[inline(always)]
fn is_real(dec: Decision, code: u32) -> bool {
    dec.count != 1 && !(dec.kind == DecisionKind::Priority && class_of(code) == class::PASS)
}

#[inline(always)]
fn u8_at(f: &[u8], at: usize) -> u8 {
    f.get(at).copied().unwrap_or(0)
}

#[inline(always)]
fn u16_at(f: &[u8], at: usize) -> u16 {
    match f.get(at..at + 2) {
        Some(&[a, b]) => u16::from_le_bytes([a, b]),
        _ => 0,
    }
}

#[inline(always)]
fn u32_at(f: &[u8], at: usize) -> u32 {
    match f.get(at..at + 4) {
        Some(&[a, b, c, d]) => u32::from_le_bytes([a, b, c, d]),
        _ => 0,
    }
}

/// Clears `Game.forced..ring_at` when non-zero in a playing game (CR 104.4b).
fn clear_forced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let clear = {
        let r = cx.g.regions();
        let used = usize::from(r.control.used);
        match r.frames.get(..FORCED + 4) {
            Some(f) if used >= FORCED + 4 => {
                u32_at(f, FORCED) != 0
                    && u8_at(f, frame::KIND) == FrameKind::Game as u8
                    && u16_at(f, frame::PC) == pc::PLAYING
            }
            _ => false,
        }
    };
    if clear && !gx_state::mutant::on("loop-choice-keeps-the-ring") {
        cx.set(FORCED, 4, 0)?;
    }
    Ok(())
}

/// An answer was accepted: unless it is a pass or the only option, it is a
/// choice, so the count and the ring clear (CR 104.4b).
#[inline(always)]
pub fn on_answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dec: Decision,
    code: u32,
) -> Result<(), StepError> {
    if is_real(dec, code) {
        clear_forced(cx)?;
    }
    Ok(())
}

#[inline(always)]
fn counts_passes() -> bool {
    gx_state::mutant::on("turn-choices-counts-passes")
}

/// An answer was accepted: if it is a real choice (a decision of more than
/// one option, and no priority pass), the `Turn` frame's `choices` goes up by
/// one, saturating (CR 733.3; the arm of the fragmented-loop rule, 04 "Loop
/// detection"). Called inside the answer's undo mark, so a cast or an
/// activation that is rolled back takes its count with it. The `Turn` frame
/// is the one above the base `Game` frame while turns are played; a new turn
/// pushes a new frame, so the count starts at 0.
#[inline(always)]
pub fn count_answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dec: Decision,
    code: u32,
) -> Result<(), StepError> {
    if is_real(dec, code) || counts_passes() {
        count_choice(cx)?;
    }
    Ok(())
}

/// [`on_answer`] and [`count_answer`] in one `is_real` check, so a pass or a
/// one-option answer pays one branch and touches no store bytes.
#[inline(always)]
pub(super) fn on_answer_and_count<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dec: Decision,
    code: u32,
) -> Result<(), StepError> {
    if is_real(dec, code) {
        clear_forced(cx)?;
        return count_choice(cx);
    }
    if counts_passes() {
        return count_choice(cx);
    }
    Ok(())
}

/// One more real choice on the `Turn` frame, if it is there.
fn count_choice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let at = FrameGame::SIZE;
    let end = at + CHOICES + 2;
    let next = {
        let r = cx.g.regions();
        let used = usize::from(r.control.used);
        let Some(f) = r.frames.get(..end).filter(|_| used >= end) else {
            return Ok(());
        };
        if u8_at(f, frame::KIND) != FrameKind::Game as u8
            || u16_at(f, frame::PC) != pc::PLAYING
            || u8_at(f, at + frame::KIND) != FrameKind::Turn as u8
        {
            return Ok(());
        }
        let n = u16_at(f, at + CHOICES);
        if n == u16::MAX {
            return Ok(());
        }
        u64::from(n + 1)
    };
    cx.set(at + CHOICES, 2, next)
}

/// At a priority grant after a resolution (the caller tests that): when
/// armed, records the fingerprint and ends the game as a draw if the last
/// three at one period agree (CR 733.4, 104.4b). Returns whether it did.
pub fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    if cx.read(FORCED, 2) < ARM || cx.game_over() {
        return Ok(false);
    }
    let clamp = *cx.env.derive.prog.tally_clamp();
    let fp = fingerprint(cx.g, &clamp);
    let (n, at) = (cx.read(RING_N, 1) as usize, cx.read(RING_N + 1, 1) as usize);
    cx.set(RING + 8 * at, 8, fp)?;
    let n = (n + 1).min(8);
    cx.set(RING_N, 2, (n | (((at + 1) % 8) << 8)) as u64)?;
    let back =
        |cx: &mut Ctx<'_, '_, J, L, G, C>, k: usize| cx.read(RING + 8 * ((at + 8 - k) % 8), 8);
    for d in 1..=4 {
        if n > 2 * d && back(cx, d) == fp && back(cx, 2 * d) == fp {
            let ev = Event::new(K::GameOver, 0).with_b(0);
            let env = &mut *cx.env;
            let rows = core::slice::from_ref(&ev);
            crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[])
                .map_err(act_error)?;
            return Ok(true);
        }
    }
    Ok(false)
}

const PRIME: u64 = 0x0000_0100_0000_01b3;

const fn pow_prime(mut n: usize) -> u64 {
    let mut acc = 1u64;
    let mut base = PRIME;
    while n > 0 {
        if n & 1 != 0 {
            acc = acc.wrapping_mul(base);
        }
        base = base.wrapping_mul(base);
        n >>= 1;
    }
    acc
}

const P_POW_2: u64 = pow_prime(2);
const P_POW_8: u64 = pow_prime(8);
const P_POW_9: u64 = pow_prime(9);
const P_POW_20: u64 = pow_prime(20);
const P_POW_64: u64 = pow_prime(64);
const P_POW_128: u64 = pow_prime(128);
const P_POW_256: u64 = pow_prime(256);
const P_POW_1024: u64 = pow_prime(1024);
const P_POW_2048: u64 = pow_prime(2048);
const P_POW_4096: u64 = pow_prime(4096);

/// Fast word-at-a-time multiplicative hash (FNV-1a word mix, finalized with
/// a splitmix shift-xor for full low-bit avalanche in hash tables).
struct Fnv(u64);

impl Fnv {
    #[inline(always)]
    fn w(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(PRIME);
    }
    /// Algebraic fold of `m` consecutive zero words (`h * PRIME^m mod 2^64`).
    #[inline(always)]
    fn zeros(&mut self, p_pow: u64) {
        self.0 = self.0.wrapping_mul(p_pow);
    }
    #[inline(always)]
    fn bytes(&mut self, v: &[u8]) {
        let (chunks, rem) = v.as_chunks::<8>();
        for c in chunks {
            self.w(u64::from_le_bytes(*c));
        }
        if !rem.is_empty() {
            let mut buf = [0u8; 8];
            for (d, &b) in buf.iter_mut().zip(rem) {
                *d = b;
            }
            self.w(u64::from_le_bytes(buf) ^ ((rem.len() as u64) << 56));
        }
    }
    #[inline(always)]
    fn finish(mut self) -> u64 {
        self.0 ^= self.0 >> 32;
        self.0 = self.0.wrapping_mul(PRIME);
        self.0 ^ (self.0 >> 32)
    }
}

/// An object reference as where it is: its zone and place in the zone's
/// order, never its slot or incarnation; a gone one is one value. A value
/// with no incarnation (a seat) is itself.
#[inline(always)]
fn pos<B: MarkOps>(r: &Regions<'_, B>, v: u32) -> u64 {
    if v == 0 {
        return 0;
    }
    let slot = resolve(r.slots, ObjRef::from_u32(v));
    let at = slot.and_then(|s| {
        let z = r.slots.get(s as usize)?.zone;
        let h = zone::header_of(r.index, z)?;
        Some(u64::from(z) << 32 | zone::position(r.order, r.zones, h, s)? as u64)
    });
    match at {
        Some(p) => p,
        None if v >> 16 == 0 => u64::from(v),
        None => u64::MAX,
    }
}

/// The canonical state's 64-bit fingerprint: what is kept, masked and hashed
/// raw is listed in hld 04 "Loop detection". References are hashed as zone
/// positions, effects by timestamp rank; incarnations and timestamps never.
/// Each this-turn tally is hashed capped at `clamp` ([`Clamp`]; masked at 0).
pub fn fingerprint<G: EmitStore>(g: &mut G, clamp: &Clamp) -> u64 {
    fingerprint_inner::<false, G>(g, clamp, 0, 0)
}

/// Zero-copy seat-redacted canonical fingerprint for transposition tables:
/// identical to copying `g`, redacting every slot hidden from `searching`
/// (`gx_view::seat_view::redact_slots`), zeroing the RNG header, and hashing.
pub fn fingerprint_redacted<G: EmitStore>(
    g: &mut G,
    clamp: &Clamp,
    searching: u8,
    n_seats: usize,
) -> u64 {
    fingerprint_inner::<true, G>(g, clamp, searching, n_seats)
}

fn fingerprint_inner<const REDACT: bool, G: EmitStore>(
    g: &mut G,
    clamp: &Clamp,
    searching: u8,
    n_seats: usize,
) -> u64 {
    let r = g.regions();
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    h.bytes(&r.header.seat_fields);
    if !REDACT {
        h.bytes(&r.header.rng);
    }
    for b in [r.header.day_night, r.header.options, r.header.planar_ctl] {
        h.w(u64::from(b));
    }
    let t = &*r.turn_plan;
    h.w(u64::from(t.turn_no) << 8 | u64::from(t.active));
    h.w(u64::from(t.cursor) << 8 | u64::from(t.bits_n_ins));
    t.skips.iter().for_each(|&s| h.w(u64::from(s)));
    h.bytes(&t.inserted);
    h.bytes(&t.extra_turns);
    seats_walk(&r, &mut h, clamp);
    h.bytes(r.cmd_damage);
    for z in r.zones.iter() {
        h.w(u64::from(z.len));
        let Some(seg) = r
            .order
            .get(z.start as usize..z.start as usize + z.len as usize)
        else {
            continue;
        };
        for &si in seg {
            let Some(s) = r.slots.get(si as usize) else {
                continue;
            };
            slot_walk::<REDACT, _>(&r, &mut h, si, s, searching, n_seats);
        }
    }
    ce_walk(&r, &mut h);
    // The seats whose secret answers the key may tell apart (CR 101.4).
    let known = if REDACT {
        secret::known(r.seat_facts, searching)
    } else {
        u8::MAX
    };
    pools_walk(&r, &mut h, known);
    locked_walk(r.locked, r.locked_free, &mut h);
    h.bytes(r.combat);
    let (mut at, used) = (0u16, r.control.used);
    while let Some(f) = super::frame_at(r.frames, used, at) {
        h.w(u64::from(f.kind as u8) << 16 | u64::from(f.pc));
        at += f.size;
    }
    h.finish()
}

/// Per seat: its record, facts (commander bytes raw) and this-turn tallies.
fn seats_walk<B: MarkOps>(r: &Regions<'_, B>, h: &mut Fnv, clamp: &Clamp) {
    let n = r.header.seat_fields[0] as usize;
    let masked = *clamp == Clamp::MASKED;
    for (i, s) in r.seats.iter().enumerate().take(n) {
        h.bytes(&s.mana_pool);
        h.bytes(&s.commander);
        h.w(s.life as u32 as u64);
        for v in [s.poison, s.rad, s.energy, u16::from(s.speed)] {
            h.w(u64::from(v));
        }
        h.bytes(&[s.designations, s.flags, s.team, s.range, s.hand_mod as u8]);
        h.w(u64::from(s.life_mod as u16) << 16
            | u64::from(s.lands_played) << 8
            | u64::from(s.adventures));
        if let Some(hist) = r.history.get(i) {
            if masked && hist.len() == 64 {
                h.zeros(P_POW_64);
            } else {
                for (id, &v) in hist.iter().enumerate() {
                    h.w(u64::from(v.min(clamp.of(id))));
                }
            }
        }
        if let Some(f) = r.seat_facts.get(i) {
            let w = [f.turns_taken, f.ring_level.into(), f.room.into(), f.dungeon];
            let w = w
                .into_iter()
                .chain([f.dungeons_done.into(), f.experience, f.tickets]);
            w.for_each(|v| h.w(u64::from(v)));
            h.w(pos(r, u32::from(f.ring_bearer)));
        }
    }
}

/// Algebraic fast path for plain visible slots (no damage/counters/spill/facts/
/// attachment/stack/cmdr/base/pile), folding 11 serial FNV words into 3 multiplies.
#[inline(always)]
fn try_hash_plain_visible(h: &mut Fnv, s: &Slot, facts: u64) -> bool {
    let any_nz = u64::from(s.damage)
        | u64::from(s.counters_0 | s.counters_1 | s.counters_2)
        | facts
        | u64::from(s.attached | s.stack_source)
        | u64::from(s.cast_x | s.cast_flags | s.stack_ability)
        | u64::from(s.cast_as | s.down)
        | u64::from(s.cmdr)
        | u64::from(s.base)
        | u64::from(s.pile)
        | u64::from(s.targets_at | s.choice_at);
    if any_nz != 0 || s.spill != END {
        return false;
    }
    let w1 = u64::from(s.card) << 24
        | u64::from(s.face) << 16
        | u64::from(s.zone) << 8
        | u64::from(s.bits_owner);
    let w2 = u64::from(s.status) << 32 | u64::from(s.known);
    h.w(w1);
    // Fold w2 + 7 zero words (`P^8`), then `ctl_base` + 1 zero word (`P^2`).
    h.0 = ((h.0 ^ w2).wrapping_mul(P_POW_8) ^ u64::from(s.ctl_base)).wrapping_mul(P_POW_2);
    true
}

/// One object: identity, status, counters, facts, links and stack words.
fn slot_walk<const REDACT: bool, B: MarkOps>(
    r: &Regions<'_, B>,
    h: &mut Fnv,
    si: u16,
    s: &Slot,
    searching: u8,
    n_seats: usize,
) {
    let hid = REDACT && gx_view::seat_view::hidden(s, searching, n_seats);
    let facts = r.facts.get(usize::from(si)).copied().unwrap_or(0);
    if hid {
        let status = s.status & gx_view::seat_view::PUBLIC_STATUS;
        let any_nz = u64::from(status)
            | u64::from(s.damage)
            | u64::from(s.known)
            | u64::from(s.counters_0 | s.counters_1 | s.counters_2)
            | facts
            | u64::from(s.attached | s.stack_source)
            | u64::from(s.cast_x | s.cast_flags | s.stack_ability)
            | u64::from(s.cast_as | s.down)
            | u64::from(s.pile)
            | u64::from(s.targets_at | s.choice_at);
        if any_nz == 0 && s.spill == END {
            let w1 = u64::from(gx_view::seat_view::UNKNOWN_CARD) << 24
                | u64::from(s.zone) << 8
                | u64::from(s.bits_owner);
            // Fold w1 + 8 zero words (`P^9`), then `ctl_base` + 1 zero word (`P^2`).
            h.0 = ((h.0 ^ w1).wrapping_mul(P_POW_9) ^ u64::from(s.ctl_base)).wrapping_mul(P_POW_2);
            return;
        }
    } else if try_hash_plain_visible(h, s, facts) {
        return;
    }
    let card = if hid {
        gx_view::seat_view::UNKNOWN_CARD
    } else {
        s.card
    };
    let face = if hid { 0 } else { s.face };
    let status = if hid {
        s.status & gx_view::seat_view::PUBLIC_STATUS
    } else {
        s.status
    };
    let cmdr = if hid { 0 } else { s.cmdr };
    let base = if hid { 0 } else { s.base };
    h.w(u64::from(card) << 24
        | u64::from(face) << 16
        | u64::from(s.zone) << 8
        | u64::from(s.bits_owner));
    h.w(u64::from(status) << 32 | u64::from(s.damage) << 16 | u64::from(s.known));
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        h.w(u64::from(c));
    }
    let mut cell = s.spill;
    while cell != END {
        let Some(c) = r.counter_spill.get(cell as usize) else {
            break;
        };
        h.w(u64::from(c.cell));
        cell = c.next;
    }
    h.w(r.facts.get(usize::from(si)).copied().unwrap_or(0));
    for v in [s.attached, s.stack_source] {
        h.w(pos(r, v));
    }
    h.w(u64::from(s.cast_x) << 32 | u64::from(s.cast_flags) << 16 | u64::from(s.stack_ability));
    h.w(u64::from(s.cast_as) << 24
        | u64::from(s.down) << 16
        | u64::from(cmdr) << 8
        | u64::from(s.ctl_base));
    h.w(u64::from(base) << 16 | u64::from(s.pile));
    use gx_state::event::stack_word::run;
    if let Some((f, c)) = run(s.targets_at) {
        for t in r.targets.iter().skip(f).take(c) {
            h.w(pos(r, t.to_u32()));
        }
    }
    if let Some((f, c)) = run(s.choice_at) {
        r.choices
            .iter()
            .skip(f)
            .take(c)
            .for_each(|&w| h.w(u64::from(w)));
    }
    // A lone event object is hashed as the group word it stands for (#6576).
    if let Some(w) = gx_state::event::emit::lone_group_word(s.choice_at) {
        h.w(u64::from(w));
    }
}

/// Shields, links, delayed and trigger records. A secret answer of a seat not in `known` is left out of its row.
fn pools_walk<B: MarkOps>(r: &Regions<'_, B>, h: &mut Fnv, known: u8) {
    for_each_used(r.shields, r.shields_free, |_, v| {
        h.w(pos(r, v.recipient));
        // The object that made it, or the chosen source that the row has in its place.
        h.w(pos(
            r,
            match gx_state::event::emit::maker(r.lki, v) {
                0 => v.source,
                it => it,
            },
        ));
        h.w(u64::from(v.remaining) << 32 | u64::from(v.source_filter) << 16 | u64::from(v.rider));
        h.w(u64::from(v.bits_controller) << 8 | u64::from(v.flags));
    });
    for_each_used(r.links, r.links_free, |_, v| {
        h.w(pos(r, v.owner));
        let hid = v.link == SECRET_LINK && secret::hidden(v.value, known);
        let value = if hid {
            secret::covered(v.value)
        } else {
            v.value
        };
        h.w(u64::from(v.link) << 16 | u64::from(value));
    });
    for_each_used(r.delayed, r.delayed_free, |_, v| {
        h.w(pos(r, v.source));
        h.w(pos(r, v.named));
        h.w(u64::from(v.routine) << 32 | u64::from(v.subject_filter) << 16 | u64::from(v.expires));
        h.bytes(&[v.kind, v.qualifier, v.controller, v.flags, v.player]);
        h.w(u64::from(v.number));
    });
    for_each_used(r.trig_records, r.trig_free, |_, v| {
        h.w(pos(r, v.source));
        h.w(u64::from(v.ability) << 16 | u64::from(v.bits_last_turn));
    });
}

/// Calls `f(i, row)` for each live row (`free` bit clear), scanning word-at-a-time.
#[inline]
fn for_each_used<T>(rows: &[T], free: &[u32], mut f: impl FnMut(usize, &T)) {
    for (wi, &word) in free.iter().enumerate() {
        let mut live = !word;
        while live != 0 {
            let b = live.trailing_zeros() as usize;
            live &= live - 1;
            let idx = wi * 32 + b;
            let Some(v) = rows.get(idx) else {
                break;
            };
            f(idx, v);
        }
    }
}

/// Folds `locked` words using `locked_free` (16 fixed-size sets whose free
/// rows are zero) to skip unused sets in O(1) while matching word-by-word FNV.
fn locked_walk(locked: &[u32], locked_free: &[u32; gx_state::store::mask_words(16)], h: &mut Fnv) {
    let [free0, ..] = *locked_free;
    if (free0 & 0xffff) == 0xffff {
        let p_all = match locked.len() {
            1024 => P_POW_1024,
            2048 => P_POW_2048,
            4096 => P_POW_4096,
            n => pow_prime(n),
        };
        h.zeros(p_all);
        return;
    }
    if locked.len().is_multiple_of(16) {
        let set_len = locked.len() / 16;
        let p_set = match set_len {
            64 => P_POW_64,
            128 => P_POW_128,
            256 => P_POW_256,
            n => pow_prime(n),
        };
        for (set_idx, set) in locked.chunks_exact(set_len).enumerate() {
            if (free0 & (1u32 << set_idx)) != 0 {
                h.zeros(p_set);
            } else {
                hash_words_chunked(set, h);
            }
        }
        return;
    }
    hash_words_chunked(locked, h);
}

fn hash_words_chunked(words: &[u32], h: &mut Fnv) {
    let (chunks, rem) = words.as_chunks::<20>();
    for chunk in chunks {
        let mut any = 0u32;
        for &w in chunk {
            any |= w;
        }
        if any == 0 {
            h.zeros(P_POW_20);
        } else {
            for &w in chunk {
                h.w(u64::from(w));
            }
        }
    }
    rem.iter().for_each(|&w| h.w(u64::from(w)));
}

#[inline]
fn hash_ce_entry<B: MarkOps>(
    r: &Regions<'_, B>,
    h: &mut Fnv,
    rank: u64,
    e: &gx_state::store::d06_layers::CeRecord,
) {
    h.w(rank);
    h.w(pos(r, e.src));
    h.w(u64::from(e.scope) << 32 | u64::from(e.until));
    h.w(u64::from(e.routine) << 24
        | u64::from(e.part) << 16
        | u64::from(e.layer) << 8
        | u64::from(e.bits_controller));
    h.w(u64::from(e.dur_kind));
    e.regs.iter().for_each(|&v| h.w(u64::from(v as u16)));
}

/// Continuous-effect records, each with its timestamp's rank among the live
/// ones (ties by index) in place of the timestamp (CR 613.7).
fn ce_walk<B: MarkOps>(r: &Regions<'_, B>, h: &mut Fnv) {
    if r.ce_free.iter().all(|&w| w == u32::MAX) {
        return;
    }
    let mut small = [(0u16, 0u32); 16];
    let mut n = 0usize;
    let mut overflow = false;
    for_each_used(r.ce, r.ce_free, |i, e| {
        if let Some(dst) = small.get_mut(n) {
            *dst = (i as u16, e.ts);
            n += 1;
        } else {
            overflow = true;
        }
    });
    if !overflow {
        let entries = small.get(..n).unwrap_or_default();
        for &(i, ts) in entries {
            let Some(e) = r.ce.get(usize::from(i)) else {
                continue;
            };
            let mut rank = 0u64;
            for &(j, ots) in entries {
                rank += u64::from((ots, j) < (ts, i));
            }
            hash_ce_entry(r, h, rank, e);
        }
        return;
    }
    ce_walk_large(r, h);
}

#[cold]
#[inline(never)]
fn ce_walk_large<B: MarkOps>(r: &Regions<'_, B>, h: &mut Fnv) {
    let mut live_ce = [(0u16, 0u32); 320];
    let mut n = 0usize;
    let mut overflow = false;
    for_each_used(r.ce, r.ce_free, |i, e| {
        if let Some(dst) = live_ce.get_mut(n) {
            *dst = (i as u16, e.ts);
            n += 1;
        } else {
            overflow = true;
        }
    });
    if !overflow {
        let entries = live_ce.get(..n).unwrap_or_default();
        for &(i, ts) in entries {
            let Some(e) = r.ce.get(usize::from(i)) else {
                continue;
            };
            let mut rank = 0u64;
            for &(j, ots) in entries {
                rank += u64::from((ots, j) < (ts, i));
            }
            hash_ce_entry(r, h, rank, e);
        }
        return;
    }
    let live = |i: usize| !zone::bit(r.ce_free, i);
    for (i, e) in r.ce.iter().enumerate().filter(|&(i, _)| live(i)) {
        let rank = (r.ce.iter().enumerate())
            .filter(|&(j, o)| live(j) && (o.ts, j) < (e.ts, i))
            .count() as u64;
        hash_ce_entry(r, h, rank, e);
    }
}

#[cfg(test)]
mod fastpath_tests {
    use super::*;

    fn naive_locked(locked: &[u32], init: u64) -> u64 {
        let mut h = Fnv(init);
        for &w in locked {
            h.w(u64::from(w));
        }
        h.0
    }

    fn naive_slot<const REDACT: bool, B: MarkOps>(
        r: &Regions<'_, B>,
        init: u64,
        si: u16,
        s: &Slot,
        searching: u8,
        n_seats: usize,
    ) -> u64 {
        let mut h = Fnv(init);
        let hid = REDACT && gx_view::seat_view::hidden(s, searching, n_seats);
        let card = if hid {
            gx_view::seat_view::UNKNOWN_CARD
        } else {
            s.card
        };
        let face = if hid { 0 } else { s.face };
        let status = if hid {
            s.status & gx_view::seat_view::PUBLIC_STATUS
        } else {
            s.status
        };
        let cmdr = if hid { 0 } else { s.cmdr };
        let base = if hid { 0 } else { s.base };
        h.w(u64::from(card) << 24
            | u64::from(face) << 16
            | u64::from(s.zone) << 8
            | u64::from(s.bits_owner));
        h.w(u64::from(status) << 32 | u64::from(s.damage) << 16 | u64::from(s.known));
        for c in [s.counters_0, s.counters_1, s.counters_2] {
            h.w(u64::from(c));
        }
        let mut cell = s.spill;
        while cell != END {
            let Some(c) = r.counter_spill.get(cell as usize) else {
                break;
            };
            h.w(u64::from(c.cell));
            cell = c.next;
        }
        h.w(r.facts.get(usize::from(si)).copied().unwrap_or(0));
        for v in [s.attached, s.stack_source] {
            h.w(pos(r, v));
        }
        h.w(u64::from(s.cast_x) << 32 | u64::from(s.cast_flags) << 16 | u64::from(s.stack_ability));
        h.w(u64::from(s.cast_as) << 24
            | u64::from(s.down) << 16
            | u64::from(cmdr) << 8
            | u64::from(s.ctl_base));
        h.w(u64::from(base) << 16 | u64::from(s.pile));
        use gx_state::event::stack_word::run;
        if let Some((f, c)) = run(s.targets_at) {
            for t in r.targets.iter().skip(f).take(c) {
                h.w(pos(r, t.to_u32()));
            }
        }
        if let Some((f, c)) = run(s.choice_at) {
            r.choices
                .iter()
                .skip(f)
                .take(c)
                .for_each(|&w| h.w(u64::from(w)));
        }
        if let Some(w) = gx_state::event::emit::lone_group_word(s.choice_at) {
            h.w(u64::from(w));
        }
        h.0
    }

    #[test]
    fn locked_walk_matches_naive_across_free_masks_and_sizes() {
        let seed = 0x1234_5678_9abc_def1u64;
        for set_len in [64usize, 128, 256] {
            let mut buf = [0u32; 4096];
            let locked = &mut buf[..16 * set_len];
            // All free.
            let mut h = Fnv(seed);
            locked_walk(locked, &[u32::MAX, 0], &mut h);
            assert_eq!(h.0, naive_locked(locked, seed));
            // Populate sets 0, 5, and 15.
            let mut free = 0xffff_ffffu32;
            for s in [0usize, 5, 15] {
                free &= !(1u32 << s);
                locked[s * set_len] = 0xdead_0000 | s as u32;
                locked[s * set_len + set_len - 1] = 0xbeef_0000 | s as u32;
            }
            let mut h = Fnv(seed);
            locked_walk(locked, &[free, 0], &mut h);
            assert_eq!(h.0, naive_locked(locked, seed));
            // Non-zero word in a 20-word chunk boundary.
            locked[5 * set_len + 21] = 7;
            let mut h = Fnv(seed);
            locked_walk(locked, &[free, 0], &mut h);
            assert_eq!(h.0, naive_locked(locked, seed));
        }
    }

    #[test]
    fn slot_walk_fastpaths_match_naive_visible_and_redacted() {
        let mut g = gx_state::store::n2::Store::EMPTY;
        g.slots[1].card = 42;
        g.slots[1].face = 1;
        g.slots[1].zone = zone::hand(1);
        g.slots[1].bits_owner = 0x11;
        g.slots[1].ctl_base = 1;
        g.slots[1].spill = END;
        let base_slot = g.slots[1];
        let seed = 0xcbf2_9ce4_8422_2325u64;

        // Test plain slot + toggling each individual non-zero field on both visible & redacted paths.
        let mut variants = [base_slot; 17];
        variants[1].status = gx_view::seat_view::PUBLIC_STATUS;
        variants[2].damage = 3;
        variants[3].known = 0x03;
        variants[4].counters_0 = 5;
        variants[5].counters_1 = 6;
        variants[6].counters_2 = 7;
        variants[7].attached = 1;
        variants[8].stack_source = 1;
        variants[9].cast_x = 4;
        variants[10].cast_flags = 2;
        variants[11].stack_ability = 1;
        variants[12].cast_as = 1;
        variants[13].down = 1;
        variants[14].cmdr = 1;
        variants[15].base = 99;
        variants[16].pile = 2;

        for (vi, &slot) in variants.iter().enumerate() {
            g.slots[1] = slot;
            g.facts[1] = if vi == 0 { 0 } else { u64::from(vi as u32 & 1) };
            let r = g.regions();
            let s = &r.slots[1];
            let mut h_vis = Fnv(seed);
            slot_walk::<false, _>(&r, &mut h_vis, 1, s, 0, r.n);
            assert_eq!(
                h_vis.0,
                naive_slot::<false, _>(&r, seed, 1, s, 0, r.n),
                "vis v={vi}"
            );
            let mut h_red = Fnv(seed);
            slot_walk::<true, _>(&r, &mut h_red, 1, s, 0, r.n);
            assert_eq!(
                h_red.0,
                naive_slot::<true, _>(&r, seed, 1, s, 0, r.n),
                "red v={vi}"
            );
        }
    }

    #[test]
    fn ce_walk_small_and_large_match_reference() {
        let mut g = gx_state::store::n2::Store::EMPTY;
        let seed = 0xabcd_ef01_2345_6789u64;
        for count in [0usize, 1, 16, 20] {
            g.ce_free.fill(u32::MAX);
            for i in 0..count {
                g.ce_free[i / 32] &= !(1u32 << (i % 32));
                g.ce[i].ts = ((count - i) as u32) * 3 + (i as u32 % 2);
                g.ce[i].routine = (i as u16) + 10;
                g.ce[i].layer = (i % 7) as u8;
            }
            let r = g.regions();
            let mut got = Fnv(seed);
            ce_walk(&r, &mut got);
            let mut want = Fnv(seed);
            ce_walk_large(&r, &mut want);
            assert_eq!(got.0, want.0, "ce_walk mismatch at count={count}");
        }
    }
}
