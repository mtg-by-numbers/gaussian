//! `gx-core::control::combat::assign`: the attacking seat's division of an
//! attacker's combat damage (CR 510.1b, 510.1c, 702.19b-702.19f, 702.2c).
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
//!   (toughness less damage marked and what other attackers assign it this
//!   step, 510.1c, see `same_step`; 1 from a deathtouch source, 702.2c),
//!   nothing may go past the blockers, so the last takes the rest. While
//!   every earlier blocker has lethal, the last takes its lethal (or what
//!   is left, if less) up to what is left, and the rest goes to the player,
//!   planeswalker or battle it attacks. With no live blocker, all of it goes
//!   there (702.19d).
//! - **Trample over planeswalkers** (702.19c, 702.19e): printed ability only
//!   (`Face::trample_over_planeswalkers`, read after `kw::TRAMPLE`). Once
//!   every blocker's amount is settled, the damage left (all of it, if
//!   unblocked) past a live planeswalker of loyalty L, whose controller is
//!   live, is one more amount, the planeswalker's: from L (lethal first) to
//!   what is left, the rest to its controller, default L. With nothing above
//!   L, or no live controller, the planeswalker takes it all with no
//!   decision. When the attacked planeswalker has left combat, assigns
//!   excess (or all, if unblocked) to that planeswalker's controller.
//! - **Plain trample whose recipient is gone** (506.4c, 702.19f): as no trample.
//!
//! - **"As though it weren't blocked"** (510.1c, 609.4): asked before a blocked attacker's
//!   amounts (`as_unblocked`), one yes (1) or no (0).
//!
//! Chosen amounts wait in the `CombatDamage` frame (`blocker` handles CR 510.1d, 702.22j-k).
mod as_unblocked;
mod blocker;
mod same_step;
mod step_divisions;
pub(super) use blocker::blocker;
use same_step::in_ask_order;

use core::mem::offset_of;
pub use step_divisions::{open_divisions, open_step_divisions};

use gx_state::event::emit::{combat_flag, protector_of};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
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

/// Bytes of a `CombatDamage` frame begun with `pairs` block pairs and `rows`
/// combat rows: the record, then one `u16` per pair and one per row padded
/// to 8 bytes (D7). With neither it is the record alone.
pub const fn frame_size(pairs: usize, rows: usize) -> usize {
    FrameDamage::SIZE + (2 * (2 * pairs + rows)).next_multiple_of(8)
}

/// One open amount decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ask {
    /// The frame slot the amount fills: a block pair (its blocker's amount),
    /// or past the pairs, the planeswalker's amount of attacker row `row`.
    pub slot: usize,
    /// The attacker's combat row.
    pub row: usize,
    /// Whether the amount is the planeswalker's (CR 702.19c).
    pub walker: bool,
    /// Whether the source is a blocker dividing among attackers (CR 510.1d).
    pub blocker: bool,
    /// Whether this asks no amount but if the attacker assigns its damage as though it weren't
    /// blocked (CR 510.1c, 609.4): 1 yes, 0 no.
    pub as_unblocked: bool,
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

/// The amount chosen for slot `p` in the damage frame at `at`, if any.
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

/// CR 702.19c, 702.19e: whether attacker `u` has printed trample over
/// planeswalkers (`Face::trample_over_planeswalkers`). Tested only after
/// `u.any(kw::TRAMPLE)` and on an object target; an attacker that lost all
/// abilities (CR 613.1f) has none.
#[inline(never)]
fn trample_over_pw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &super::Unit,
) -> bool {
    use gx_view::chars::{self, ch_flag};
    use gx_view::derive::Buffer;
    // Engine points (CR 702.19e, 702.19f): wrong, trample over planeswalkers
    // read as plain trample, or plain trample read as trample over
    // planeswalkers.
    if gx_state::mutant::on("trample-over-pw-is-plain") {
        return false;
    }
    if gx_state::mutant::on("plain-trample-overflows") {
        return true;
    }
    let prog = cx.env.derive.prog;
    let si = usize::from(u.obj.slot);
    let r = cx.g.regions();
    let patches = &*r.patches;
    let Some(s) = r.slots.get(si) else {
        return false;
    };
    let v = cx.d.view();
    let copies = chars::copies(v.ce_orders);
    chars::get(&v, si).is_some_and(|e| e.flags & ch_flag::LOST_ALL == 0)
        && chars::ability_faces(prog, (copies, patches), s, v.chars, si)
            .any(|(card, face)| prog.face(card, face).trample_over_planeswalkers)
}

/// An attacked planeswalker: its loyalty and its controller seat when live.
type Pw = (u32, Option<u8>);

/// CR 702.19c: the loyalty and live controller of attacked object `to`;
/// `None` for anything but a planeswalker (a battle takes all of it).
#[inline(never)]
fn pw_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u32,
) -> Option<Pw> {
    let pw = damage::unit_of(cx, to)?;
    if pw.types & super::ty::PLANESWALKER == 0 {
        return None;
    }
    let r = cx.g.regions();
    let si = usize::from(pw.obj.slot);
    let loyalty = r.slots.get(si).map_or(0, |s| {
        gx_view::sba_cand::counters_in(r.counter_spill, s, gx_view::sba_cand::counter::LOYALTY)
    });
    let ctrl = (cx.live_mask() & (1 << pw.controller) != 0).then_some(pw.controller);
    Some((loyalty, ctrl))
}

/// CR 702.19c: the planeswalker's share of `left` damage past the blockers
/// (all of it, unless the attacker's controller divides it with the
/// planeswalker's live controller): `Ok(n)`, or the open amount. Lethal (the
/// loyalty) first; default that, the split before the choice existed.
#[inline(never)]
fn walker_share<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, i, seat): (u16, usize, u8),
    to: u32,
    left: u32,
) -> Result<Result<u32, Ask>, StepError> {
    let Some((loyalty, Some(_))) = pw_of(cx, to) else {
        return Ok(Ok(left));
    };
    let lo = loyalty.min(left);
    if lo == left {
        return Ok(Ok(left));
    }
    let slot = super::n_pairs(cx.g) + i;
    Ok(match as_unblocked::walker_amount(cx, at, slot) {
        Some(_) if gx_state::mutant::on("trample-walker-share-ignores-choice") => Ok(lo),
        Some(v) => Ok(v.clamp(lo, left)),
        None => Err(Ask {
            slot,
            row: i,
            walker: true,
            blocker: false,
            as_unblocked: false,
            lo,
            hi: left,
            default: lo,
            seat,
        }),
    })
}

/// CR 702.19c: stages `left` damage from `src` onto attacked object `to`
/// when `src` has trample over planeswalkers: `share` onto a planeswalker
/// and the rest onto its live controller seat; all onto a battle.
#[inline(never)]
fn stage_over_pw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (src, to): (u32, u32),
    (left, share): (u32, u32),
    mut k: usize,
) -> Result<usize, StepError> {
    let ctrl = pw_of(cx, to).and_then(|p| p.1);
    if share > 0 {
        stage(cx, k, exec::damage(src, to, share, true))?;
        k += 1;
    }
    if let (Some(c), true) = (ctrl, left > share) {
        stage(cx, k, exec::damage(src, u32::from(c), left - share, true))?;
        k += 1;
    }
    Ok(k)
}

/// CR 702.19e: when the planeswalker that attacker `c` attacks has left combat, the player who
/// controlled it, whom an attacker with trample over planeswalkers may still assign excess damage
/// to: the row's defending player. `None` for a seat target, a battle, or a player who left.
#[inline(never)]
fn removed_pw_controller<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Combatant,
) -> Option<u8> {
    use gx_view::chars;
    use gx_view::derive::Buffer;
    if (c.target as usize) < cx.seats() {
        return None;
    }
    let o = ObjRef::from_u32(c.target);
    let si = usize::from(o.slot);
    let (card, face, same) = {
        let sl = cx.g.regions().slots.get(si)?;
        if protector_of(sl.cmdr).is_some() {
            return None;
        }
        (sl.card, sl.face, sl.incarnation == o.incarnation)
    };
    let walker = super::ty::PLANESWALKER;
    let now = same && chars::get(&cx.d.view(), si).is_some_and(|e| chars::types(&e) & walker != 0);
    if !now && cx.env.derive.prog.face(card, face).types & walker == 0 {
        return None;
    }
    let seat = c.defending.checked_sub(1)?;
    (cx.live_mask() & 1 << seat != 0).then_some(seat)
}

/// Stages an unblocked attacker's combat damage (CR 510.1b, 702.19c, 702.19e).
fn stage_unblocked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Combatant,
    u: &super::Unit,
    power: u32,
    k: usize,
) -> Result<usize, StepError> {
    if let Some(to) = damage::recipient(cx, c.target) {
        stage(cx, k, exec::damage(c.obj, to, power, true))?;
        return Ok(k + 1);
    }
    if u.any(kw::TRAMPLE)
        && (c.target as usize) >= cx.seats()
        && trample_over_pw(cx, u)
        && let Some(seat) = removed_pw_controller(cx, c)
    {
        stage(cx, k, exec::damage(c.obj, u32::from(seat), power, true))?;
        return Ok(k + 1);
    }
    Ok(k)
}

/// An unblocked attacker with trample at an object: with trample over
/// planeswalkers and a live planeswalker, the planeswalker's amount is open
/// or settled and staged (CR 702.19c); otherwise the plain assignment.
#[inline(never)]
fn unblocked_trample<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (i, c): (usize, &Combatant),
    (u, power): (&super::Unit, u32),
    (k, put): (usize, bool),
) -> Result<Walk, StepError> {
    if let Some(to) = damage::recipient(cx, c.target)
        && (to as usize) >= cx.seats()
        && trample_over_pw(cx, u)
    {
        // CR 702.22j: also of a blocked one whose damage passes its blockers (`as_unblocked`).
        let seat = blocker::attacker_assigner(cx, i, u.controller);
        let share = match walker_share(cx, (at, i, seat), to, power)? {
            Ok(n) => n,
            Err(a) => return Ok(Walk::Ask(a)),
        };
        if put {
            return stage_over_pw(cx, (c.obj, to), (power, share), k).map(Walk::Done);
        }
        return Ok(Walk::Done(k));
    }
    if put {
        return stage_unblocked(cx, c, u, power, k).map(Walk::Done);
    }
    Ok(Walk::Done(k))
}

/// The trample overflow recipient for a blocked attacker `i` (CR 702.19b, 702.19e);
/// none when a banding blocker hands the assignment to the defending player, who
/// divides among the blockers only (CR 702.22j).
fn trample_recipient<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    c: &Combatant,
    (i, u): (usize, &super::Unit),
) -> Option<u32> {
    if !u.any(kw::TRAMPLE) || blocker::attacker_assigner(cx, i, u.controller) != u.controller {
        return None;
    }
    if let Some(to) = damage::recipient(cx, c.target) {
        return Some(to);
    }
    if (c.target as usize) >= cx.seats() && trample_over_pw(cx, u) {
        return removed_pw_controller(cx, c).map(u32::from);
    }
    None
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
    let power = damage::dealt(cx, &u);
    if power == 0 || !damage::deals(c, &u, step) {
        return Ok(Walk::Done(k));
    }
    let through = match c.flags & combat_flag::BLOCKED {
        0 => true,
        _ => match as_unblocked::settled(cx, at, (i, c), &u) {
            Ok(yes) => yes,
            Err(a) => return Ok(Walk::Ask(a)),
        },
    };
    if through {
        if u.any(kw::TRAMPLE) && (c.target as usize) >= cx.seats() {
            return unblocked_trample(cx, at, (i, c), (&u, power), (k, put));
        }
        if put {
            k = stage_unblocked(cx, c, &u, power, k)?;
        }
        return Ok(Walk::Done(k));
    }
    let over = trample_recipient(cx, c, (i, &u));
    let deathtouch = u.any(kw::DEATHTOUCH);
    let m = damage::live_blockers(cx, i);
    let seat = blocker::attacker_assigner(cx, i, u.controller);
    // Engine point (CR 702.19d): wrong, no blocker left assigns nothing.
    let over = over.filter(|_| m != 0 || !gx_state::mutant::on("trample-no-blocker-assigns-none"));
    let (mut left, mut short, mut seen) = (power, false, 0);
    for p in 0..super::n_pairs(cx.g) {
        let Some((b, obj)) = damage::pair_blocker(cx, p, i) else {
            continue;
        };
        seen += 1;
        let rest = (b.toughness.max(0) as u32).saturating_sub(u32::from(b.damage));
        let rest = rest.saturating_sub(same_step::same_step(cx, at, step, i, p));
        let lethal = if deathtouch { rest.min(1) } else { rest };
        let (lo, hi, default) = bounds(left, lethal, seen == m, over.is_some() && !short);
        let n = match chosen(cx, at, p) {
            Some(v) => v.clamp(lo, hi),
            None if lo == hi => lo,
            None => {
                return Ok(Walk::Ask(Ask {
                    slot: p,
                    row: i,
                    walker: false,
                    blocker: false,
                    as_unblocked: false,
                    lo,
                    hi,
                    default,
                    seat,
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
    if left > 0
        && let Some(to) = over
    {
        if (to as usize) >= cx.seats() && trample_over_pw(cx, &u) {
            // CR 702.19c: the planeswalker's amount past the blockers.
            match walker_share(cx, (at, i, seat), to, left)? {
                Ok(share) if put => k = stage_over_pw(cx, (c.obj, to), (left, share), k)?,
                Ok(_) => {}
                Err(a) => return Ok(Walk::Ask(a)),
            }
        } else if put && !gx_state::mutant::on("trample-excess-lost") {
            // Engine point (CR 702.19): wrong, the excess assigned to the
            // player or planeswalker is never dealt.
            stage(cx, k, exec::damage(c.obj, to, left, true))?;
            k += 1;
        }
    }
    Ok(Walk::Done(k))
}

/// The first open amount of the damage frame at `at`, attackers in
/// [`in_ask_order`] (CR 510.1).
fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> Result<Option<Ask>, StepError> {
    let step = damage::step_of(cx, at);
    super::pull(cx)?;
    let first = in_ask_order(cx, |cx, i, c| {
        Ok(match attacker(cx, at, (i, c), 0, step, false)? {
            Walk::Ask(a) => Some(a),
            Walk::Done(_) => None,
        })
    })?;
    if first.is_some() {
        return Ok(first);
    }
    blocker::pending(cx, at, step)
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
        // What the answer means, for a client that reads the frame.
        reg: u8::from(a.as_unblocked),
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

/// Whether the damage `Choose` frame `f` still has an amount to ask for.
pub(crate) fn asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    matches!(open(cx, f), Ok(Some(a)) if a.lo <= a.hi)
}

/// The default amount of the damage `Choose` frame `f` (today's division:
/// see the module doc); `None` when it poses no amount.
pub fn default_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u32> {
    open(cx, f).ok().flatten().map(|a| a.default)
}

/// Most live blockers a [`Division`] lists. The rules set no such number (CR
/// 509.1a); past it a client gets no division and stops.
pub const DIVISION_MAX: usize = 32;

/// Where a blocked attacker's damage may go past its blockers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Over {
    /// Nowhere: no trample, or trample with nothing to receive it
    /// (CR 702.19f).
    None,
    /// The seat or the planeswalker or battle (an object reference) the
    /// attacker attacks (CR 702.19b, 702.19d).
    Recipient(u32),
    /// A live planeswalker attacked by a trampler with trample over
    /// planeswalkers (CR 702.19c): the walker takes its loyalty first, then
    /// the seat divides the rest between it and its controller (see
    /// [`Division::walker`]).
    Walker(u32),
    /// The controller seat of an attacked planeswalker that left combat
    /// (CR 702.19e).
    Controller(u32),
}

/// The pending combat damage amount of an attacker, read-only: whom the
/// attacker divides its damage among and what each blocker needs (CR 510.1c,
/// 702.19b, 702.2c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Division {
    /// The attacking object.
    pub attacker: u32,
    /// Its damage to divide.
    pub total: u32,
    /// How many live blockers, in block-pair order.
    pub n: usize,
    /// Each live blocker's object, in block-pair order.
    pub blockers: [u32; DIVISION_MAX],
    /// Each live blocker's lethal: toughness less damage marked and the
    /// damage other attackers assign it this step (CR 510.1c), 1 from a
    /// deathtouch source (CR 702.2c).
    pub lethal: [u32; DIVISION_MAX],
    /// The amount already chosen per blocker (`None` while unchosen or settled
    /// without a decision).
    pub chosen: [Option<u32>; DIVISION_MAX],
    /// The blocker index the open ask is for.
    pub current: usize,
    /// The open ask's bounds.
    pub lo: u32,
    pub hi: u32,
    /// The seat that announces the division: the attacker's controller, or
    /// the defending player when the attacker is blocked by a creature with
    /// banding (CR 510.1c, 702.22j).
    pub assigner: u8,
    /// What the trample excess goes to.
    pub over: Over,
    /// The planeswalker's split of [`Over::Walker`], when its controller is
    /// live and so may receive damage (CR 702.19c); `None` otherwise.
    pub walker: Option<WalkerSplit>,
}

/// The split of the damage past the blockers between an attacked
/// planeswalker and its controller (CR 702.19c).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WalkerSplit {
    /// The planeswalker's controller seat, a further recipient.
    pub controller: u32,
    /// The planeswalker's lethal: its loyalty. The controller may receive
    /// damage only once the planeswalker has this much.
    pub lethal: u32,
    /// The amount already chosen for the planeswalker, if any. The open ask
    /// is for it when [`Division::current`] is [`Division::n`].
    pub chosen: Option<u32>,
}

/// The pending combat damage ask `f` as a [`Division`]: `None` when `f` poses
/// no amount, or the attacker has more than [`DIVISION_MAX`] live blockers.
/// An attacker's planeswalker amount (CR 702.19c) is the ask at
/// `current == n`.
/// Read-only and out of line: the bounds are the walk's own.
#[inline(never)]
pub fn division<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Division> {
    let a = open(cx, f).ok().flatten()?;
    let dest = cx.read(usize::from(f.at) + DEST, 2) as u16;
    division_of(cx, dest, &a)
}

/// The [`Division`] of the open amount `a` of the damage frame at `dest`.
fn division_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    a: &Ask,
) -> Option<Division> {
    if a.blocker {
        return blocker::division_of(cx, dest, a);
    }
    if a.as_unblocked {
        return None;
    }
    let i = a.row;
    let c = super::row(cx.g, i)?;
    let u = damage::unit_of(cx, c.obj)?;
    let over = match trample_recipient(cx, &c, (i, &u)) {
        None => Over::None,
        Some(to) if (to as usize) < cx.seats() && damage::recipient(cx, c.target) != Some(to) => {
            Over::Controller(to)
        }
        Some(to) if (to as usize) >= cx.seats() && trample_over_pw(cx, &u) => Over::Walker(to),
        Some(to) => Over::Recipient(to),
    };
    let deathtouch = u.any(kw::DEATHTOUCH);
    let step = damage::step_of(cx, dest);
    let mut dv = Division {
        attacker: c.obj,
        total: damage::dealt(cx, &u),
        n: 0,
        blockers: [0; DIVISION_MAX],
        lethal: [0; DIVISION_MAX],
        chosen: [None; DIVISION_MAX],
        current: 0,
        lo: a.lo,
        hi: a.hi,
        assigner: a.seat,
        over,
        walker: None,
    };
    for p in 0..super::n_pairs(cx.g) {
        let Some((b, obj)) = damage::pair_blocker(cx, p, i) else {
            continue;
        };
        let k = dv.n;
        let rest = (b.toughness.max(0) as u32).saturating_sub(u32::from(b.damage));
        let rest = rest.saturating_sub(same_step::same_step(cx, dest, step, i, p));
        let pick = chosen(cx, dest, p);
        // Past `DIVISION_MAX` live blockers there is no slot: no division.
        *dv.blockers.get_mut(k)? = obj;
        *dv.lethal.get_mut(k)? = if deathtouch { rest.min(1) } else { rest };
        *dv.chosen.get_mut(k)? = pick;
        if !a.walker && p == a.slot {
            dv.current = k;
        }
        dv.n += 1;
    }
    if a.walker {
        dv.current = dv.n;
    }
    if let Over::Walker(to) = over
        && let Some((lethal, Some(ctrl))) = pw_of(cx, to)
    {
        let slot = super::n_pairs(cx.g) + i;
        let chosen = as_unblocked::walker_amount(cx, dest, slot);
        dv.walker = Some(WalkerSplit {
            controller: u32::from(ctrl),
            lethal,
            chosen,
        });
    }
    Some(dv)
}

/// Whether the damage `Choose` frame `f` asks for no amount but if the attacker assigns its damage
/// as though it weren't blocked (CR 510.1c, 609.4).
pub fn asks_as_unblocked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    open(cx, f).is_ok_and(|a| a.is_some_and(|a| a.as_unblocked))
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
    let off = AMOUNTS + 2 * a.slot;
    if off + 2 > size {
        return Err(StepError::BadFrame(dest));
    }
    let n = n.min(a.hi).max(a.lo);
    let word = if a.as_unblocked {
        as_unblocked::word(n)
    } else {
        n + 1
    };
    cx.set(usize::from(dest) + off, 2, u64::from(word))
}
