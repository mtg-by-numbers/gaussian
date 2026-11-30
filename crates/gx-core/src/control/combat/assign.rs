//! `gx-core::control::combat::assign`: the attacking seat's division of an
//! attacker's combat damage (CR 510.1b, 510.1c, 702.19b, 702.19d, 702.2c).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Damage
//! assignment shape" and "Damage assignment".
//!
//! A blocked attacker's damage goes to its live blockers in block-pair
//! order, one amount each, as a sequential `Choose`
//! ([`kind::DAMAGE`](crate::control::choose::kind::DAMAGE)) the attacking
//! creature's controller answers: `CHOOSE | n` for each amount `n` from `lo`
//! to `hi`, ascending, so a decision has at most P+1 options. A blocker whose
//! bounds leave one amount takes it with no decision; so does the last
//! blocker of an attacker without trample (510.1c: the rest). The bounds:
//!
//! - **No trample** (510.1c, pinned 2026-11-06 text: no damage assignment
//!   order): any amount from 0 to what is left; the last blocker the rest.
//! - **Trample with a recipient** (702.19b): any amount from 0 to what is
//!   left for each blocker but the last. Once a blocker has less than lethal
//!   (toughness less damage marked; 1 from a deathtouch source, 702.2c),
//!   nothing may go past the blockers, so the last takes the rest. While
//!   every earlier blocker has lethal, the last takes its lethal (or what
//!   is left, if less) up to what is left, and the rest goes to the player,
//!   planeswalker or battle it attacks. With no live blocker, all of it goes
//!   there (702.19d).
//! - **Trample whose recipient is gone** (506.4c, 702.19f): as no trample.
//!
//! Every chosen amount waits in the `CombatDamage` frame, one `u16` per
//! block pair after its record (`amount + 1`, 0 while unchosen), so the
//! step's assignments are still one batch (510.2) after any number of
//! decisions. The frame is that long only when the step began with block
//! pairs. The default amount ([`default_amount`], what a seat that never
//! answers differently gets) is the division before the choice existed:
//! lethal to each blocker in block order, the rest to the last, a
//! trampler's excess to what it attacks. One blocker blocks one attacker
//! (no "block an additional creature" records yet, `block`), so lethal
//! never counts another attacker's assignment of the same step.

use core::mem::offset_of;

use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d10_combat::{Combatant, FrameDamage};

use super::{damage, kw};
use crate::control::choose::{self, kind};
use crate::control::step::stage;
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::exec;
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Offset of the amount array in a `CombatDamage` frame: after the record.
const AMOUNTS: usize = FrameDamage::SIZE;
const DEST: usize = offset_of!(FrameChoose, dest);
const PICKED: usize = offset_of!(FrameChoose, picked);
/// Where a `Choose` frame keeps the chosen amount: its pick set.
const SET: usize = FrameChoose::SIZE;

/// Bytes of a `CombatDamage` frame begun with `pairs` block pairs: the
/// record, then one `u16` per pair padded to 8 bytes (D7). With no pair it
/// is the record alone.
pub const fn frame_size(pairs: usize) -> usize {
    FrameDamage::SIZE + (2 * pairs).next_multiple_of(8)
}

/// One open amount decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ask {
    /// The block pair whose blocker the amount goes to.
    pub pair: usize,
    /// Fewest damage it may take.
    pub lo: u32,
    /// Most damage it may take.
    pub hi: u32,
    /// The default amount (see the module doc).
    pub default: u32,
    /// Who answers: the attacking creature's controller (510.1c).
    pub seat: u8,
}

/// What one attacker's walk found.
pub(super) enum Walk {
    /// Every amount is settled; rows staged up to this index.
    Done(usize),
    /// An amount is open.
    Ask(Ask),
}

/// An amount's bounds and default: `left` to divide, the blocker's
/// `lethal`, whether it is the `last` live blocker, and whether damage may
/// still go past the blockers (`open`: trample, a recipient, and every
/// earlier blocker has lethal).
const fn bounds(left: u32, lethal: u32, last: bool, open: bool) -> (u32, u32, u32) {
    let low = if lethal < left { lethal } else { left };
    match (last, open) {
        (true, false) => (left, left, left),
        (true, true) => (low, left, low),
        _ => (0, left, low),
    }
}

/// The amount chosen for pair `p` in the damage frame at `at`, if any.
fn chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    p: usize,
) -> Option<u32> {
    let f = cx.frame(at)?;
    let off = AMOUNTS + 2 * p;
    if off + 2 > usize::from(f.size) {
        return None;
    }
    let v = cx.read(usize::from(at) + off, 2) as u32;
    v.checked_sub(1)
}

/// Walks attacker row `i` (`c`) in the damage frame at `at` for step
/// `step`: stages its assignments from row `k` when `put`, or stops at its
/// first open amount.
pub(super) fn attacker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (i, c): (usize, &Combatant),
    mut k: usize,
    step: u8,
    put: bool,
) -> Result<Walk, StepError> {
    let Some(u) = damage::unit_of(cx, c.obj) else {
        return Ok(Walk::Done(k));
    };
    let power = u.power.max(0) as u32;
    if power == 0 || !damage::deals(c, &u, step) {
        return Ok(Walk::Done(k));
    }
    if c.flags & combat_flag::BLOCKED == 0 {
        // 510.1b: an unblocked attacker deals it all to what it attacks.
        if put && let Some(to) = damage::recipient(cx, c.target) {
            stage(cx, k, exec::damage(c.obj, to, power, true))?;
            k += 1;
        }
        return Ok(Walk::Done(k));
    }
    let over = if u.any(kw::TRAMPLE) {
        damage::recipient(cx, c.target)
    } else {
        None
    };
    let deathtouch = u.any(kw::DEATHTOUCH);
    let m = damage::live_blockers(cx, i);
    let (mut left, mut short, mut seen) = (power, false, 0);
    for p in 0..super::n_pairs(cx.g) {
        let Some((b, obj)) = damage::pair_blocker(cx, p, i) else {
            continue;
        };
        seen += 1;
        let rest = (b.toughness.max(0) as u32).saturating_sub(u32::from(b.damage));
        let lethal = if deathtouch { rest.min(1) } else { rest };
        let (lo, hi, default) = bounds(left, lethal, seen == m, over.is_some() && !short);
        let n = match chosen(cx, at, p) {
            Some(v) => v.clamp(lo, hi),
            None if lo == hi => lo,
            None => {
                return Ok(Walk::Ask(Ask {
                    pair: p,
                    lo,
                    hi,
                    default,
                    seat: u.controller,
                }));
            }
        };
        short |= n < lethal;
        if put && n > 0 {
            stage(cx, k, exec::damage(c.obj, obj, n, true))?;
            k += 1;
        }
        left -= n;
    }
    if put
        && left > 0
        && let Some(to) = over
    {
        stage(cx, k, exec::damage(c.obj, to, left, true))?;
        k += 1;
    }
    Ok(Walk::Done(k))
}

/// The first open amount of the damage frame at `at`, attackers in row
/// order (CR 510.1).
fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<Option<Ask>, StepError> {
    let step = damage::step_of(cx, at);
    super::pull(cx);
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if c.flags & combat_flag::BLOCKED == 0 || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        if let Walk::Ask(a) = attacker(cx, at, (i, &c), 0, step, false)? {
            return Ok(Some(a));
        }
    }
    Ok(None)
}

/// Pushes the `Choose` for `a` above the damage frame at `at`.
pub(super) fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    a: &Ask,
) -> Result<(), StepError> {
    let spec = choose::Spec {
        kind: kind::DAMAGE,
        seat: a.seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: at,
        reg: 0,
    };
    choose::push(cx, &spec).map(|_| ())
}

/// The open amount the `Choose` frame `f` poses.
fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Ask>, StepError> {
    if f.kind != FrameKind::Choose || choose::ckind(cx, f) & 0x0f != kind::DAMAGE {
        return Ok(None);
    }
    let dest = cx.read(usize::from(f.at) + DEST, 2) as u16;
    match cx.frame(dest) {
        Some(d) if d.kind == FrameKind::CombatDamage => pending(cx, dest),
        _ => Ok(None),
    }
}

/// The default amount of the damage `Choose` frame `f` (today's division:
/// see the module doc); `None` when it poses no amount.
pub fn default_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u32> {
    open(cx, f).ok().flatten().map(|a| a.default)
}

/// The legal list of the damage `Choose` frame `f`: `CHOOSE | n` for `n`
/// from `lo` to `hi`.
pub(crate) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let Ok(Some(a)) = open(cx, f) else {
        return;
    };
    for n in a.lo..=a.hi {
        if !sink.push(code(class::CHOOSE, n)) {
            return;
        }
    }
}

/// Answers the damage `Choose` frame `f`: `CHOOSE | n` within the bounds is
/// kept in the frame's pick set until [`deliver`]; anything else is out of
/// range.
pub(crate) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let a = open(cx, f)?.ok_or(StepError::OutOfRange)?;
    let n = arg_of(action);
    if class_of(action) != class::CHOOSE || n < a.lo || n > a.hi {
        return Err(StepError::OutOfRange);
    }
    let at = usize::from(f.at);
    cx.set(at + SET, 2, u64::from(n))?;
    cx.set(at + PICKED, 1, 1)
}

/// Hands the chosen amount (the default when the seat could not answer) to
/// the damage frame: its pair's slot in the amount array.
pub(crate) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let Some(a) = open(cx, f)? else {
        return Ok(());
    };
    let at = usize::from(f.at);
    let n = if cx.read(at + PICKED, 1) > 0 {
        cx.read(at + SET, 2) as u32
    } else {
        a.default
    };
    let dest = cx.read(at + DEST, 2) as u16;
    let size = cx.frame(dest).map_or(0, |d| usize::from(d.size));
    let off = AMOUNTS + 2 * a.pair;
    if off + 2 > size {
        return Err(StepError::BadFrame(dest));
    }
    cx.set(
        usize::from(dest) + off,
        2,
        u64::from(n.min(a.hi).max(a.lo)) + 1,
    )
}
