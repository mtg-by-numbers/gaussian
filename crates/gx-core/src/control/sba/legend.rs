//! The legend rule's choices (CR 704.5j): legends that one player controls and that share a name are
//! a choice of that player, who keeps one; the rest go, all choices in one batch (704.3).
//!
//! A legend with two names (CR 709.4a) can be in two choices. It stays only if it is kept in both,
//! and each choice is made over all legends with the name as the pass began. Legends that share
//! both names, and no legend with one of them, are one choice.
//!
//! The answers are the bits of the 704.5j set: a set bit goes, the kept one is cleared. That says
//! which choices are made as long as nobody has two names. A choice with such a legend is `linked`,
//! and the head's `count` holds how many of them are made: `seat + 1` in the high byte, for the
//! choices come seat by seat, and their number in the low byte; 0 for none.

use gx_prog::table::name::each;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::{self, obj};

use super::rows::{bits, has, put_bit};
use super::{COUNT, MAX_SET, SETS, STEP, exempt, obj_set, stage};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, class, code};

/// A legend's (names, controller) key (09-legend-group).
type LegendKey = (u32, u8);

/// One choice: the legends of `seat` that have `name`.
#[derive(Clone, Copy)]
pub(super) struct Group {
    /// Who chooses.
    pub(super) seat: u8,
    /// The name, as [`each`] gives it.
    name: u32,
    /// The key of the first legend that has it.
    first: LegendKey,
    /// Of a choice with a legend that has two names, its number among those of `seat`.
    linked: Option<u8>,
}

impl Group {
    /// Whether a legend with key `y` is in it. The point `legends-need-every-name` is in
    /// `same_legend`.
    fn has(&self, y: LegendKey) -> bool {
        named(y, self.name) && sba_cand::same_legend(y, self.first)
    }
}

/// Whether `name` is one of the names of a legend with key `y`.
fn named(y: LegendKey, name: u32) -> bool {
    each(y.0).contains(&name)
}

/// Whether a legend with key `y` shares a name with one of key `k` (CR 704.5j, 201.2a).
pub(super) fn in_group(y: Option<LegendKey>, k: LegendKey) -> bool {
    y.is_some_and(|y| sba_cand::same_legend(y, k))
}

/// The answers so far: the frame's 704.5j set and its `count`.
struct Answers {
    set: [u8; MAX_SET],
    count: u16,
}

impl Answers {
    fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
    ) -> Self {
        let count = cx.read(f.at as usize + COUNT, 2) as u16;
        let mut set = [0u8; MAX_SET];
        let r = cx.g.regions();
        let src = obj_set(r.frames, f, r.slots.len() / 8, obj::LEGEND);
        if let Some(dst) = set.get_mut(..src.len()) {
            dst.copy_from_slice(src);
        }
        Self { set, count }
    }
}

/// The head's `count` after a departure at one of these choices: [`regather`] has the linked ones
/// made anew.
const AGAIN: u16 = u16::MAX;

/// CR 800.4a: a seat left while a choice of frame `f` was open. The linked choices made so far may
/// not be of the same legends now, so they are made again. Nothing for another frame or stage.
#[cold]
pub(in crate::control) fn departed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let open = f.kind == FrameKind::Sba && cx.read(at + STEP, 1) == u64::from(stage::CHOOSE);
    // Engine point (CR 800.4a): wrong, the choices stand though a legend of theirs left.
    let stand = gx_state::mutant::on("legend-choices-outlast-a-departure");
    if !open || stand {
        return Ok(());
    }
    cx.set(at + COUNT, 2, u64::from(AGAIN))
}

/// Legends the walk holds; past this it asks the slots again.
const HELD: usize = 32;

/// Calls `visit` with each choice of the pass, in APNAP order from the active seat (CR 101.4) and
/// then by the slot of its first legend, and with whether one of its legends is no longer pending
/// in `set`, until it returns true.
fn walk<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    set: &[u8],
    mut visit: impl FnMut(Group, bool) -> bool,
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let free = exempt::set(cx);
    let (live, n) = (cx.live_mask(), cx.seats());
    // No slot at or past `slot_high` has held an object, so no walk goes there.
    let hi = usize::from(cx.g.regions().header.slot_high);
    let facts = cx.g.facts();
    let v = cx.d.view();
    let s = hi.min(facts.slots.len());
    let from =
        |lo: usize| (lo..s).filter_map(|y| exempt::key(&free, &facts, &v, y).map(|k| (y, k)));
    // One pass over the slots finds the legends, so the walk is not S squared.
    let (mut held, mut nh, mut rest) = ([(0usize, (0u32, 0u8)); HELD], 0, s);
    for x in from(0) {
        let Some(h) = held.get_mut(nh) else {
            rest = x.0;
            break;
        };
        *h = x;
        nh += 1;
    }
    let all = || held.iter().take(nh).copied().chain(from(rest));
    for seat in crate::control::priority::apnap(facts.active, live, n) {
        let mut linked = 0u8;
        for x in all().filter(|x| x.1.1 == seat) {
            if found_by(x, all, set, &mut linked, &mut visit) {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// [`walk`]'s step at legend `y` with key `first`: `visit` gets each choice that has it as its first
/// legend, by the order of its names. `all` are the legends by slot, `linked` counts the seat's
/// linked choices.
fn found_by<I: Iterator<Item = (usize, LegendKey)>>(
    (y, first): (usize, LegendKey),
    all: impl Fn() -> I,
    set: &[u8],
    linked: &mut u8,
    mut visit: impl FnMut(Group, bool) -> bool,
) -> bool {
    let [a, b] = each(first.0);
    let sharing = || all().filter(move |x| sba_cand::same_legend(x.1, first));
    // The same legends have both names: one choice.
    let once = b != 0 && sharing().all(|x| named(x.1, a) && named(x.1, b));
    for name in [a, if once { 0 } else { b }] {
        let of = || sharing().filter(move |x| named(x.1, name));
        if name == 0 || of().next().is_none_or(|x| x.0 != y) || of().nth(1).is_none() {
            continue;
        }
        let two = of().any(|x| x.1.0 >> 16 != 0);
        let g = Group {
            seat: first.1,
            name,
            first,
            linked: two.then_some(*linked),
        };
        *linked = linked.saturating_add(u8::from(two));
        if visit(g, of().any(|x| !has(set, x.0))) {
            return true;
        }
    }
    false
}

/// Whether linked choice `nth` of `seat` is made, by the head's `count`.
fn made(count: u16, (active, n): (u8, usize), seat: u8, nth: u8) -> bool {
    let Some(at) = (count >> 8).checked_sub(1) else {
        return false;
    };
    let turn = |s: usize| (s + n - usize::from(active) % n) % n;
    let (seat, at) = (turn(usize::from(seat)), turn(usize::from(at)));
    seat < at || seat == at && u16::from(nth) < count & 0xFF
}

/// The open choice: the first one not made yet. One without two-named legends is made when one of
/// its legends is no longer pending, the kept one.
pub(super) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Group>, StepError> {
    let ans = Answers::of(cx, f);
    if ans.set.iter().all(|&b| b == 0) {
        return Ok(None);
    }
    let round = (crate::control::step::active(cx.g), cx.seats());
    let mut found = None;
    walk(cx, &ans.set, |g, kept| {
        let done = g
            .linked
            .map_or(kept, |nth| made(ans.count, round, g.seat, nth));
        found = (!done).then_some(g);
        !done
    })?;
    Ok(found)
}

/// The legend choice's legal list: `CHOOSE | OBJECT_BASE + slot` per legend of the open choice, by
/// slot (canonical order).
pub(super) fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let Some(g) = open(cx, f)? else {
        return Ok(());
    };
    let set = members(cx, g);
    for si in bits(&set, 8 * MAX_SET) {
        if !sink.push(code(class::CHOOSE, OBJECT_BASE + si as u32)) {
            break;
        }
    }
    Ok(())
}

/// The legends of `g`, as a slot set.
fn members<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    g: Group,
) -> [u8; MAX_SET] {
    let free = exempt::set(cx);
    let hi = usize::from(cx.g.regions().header.slot_high);
    let facts = cx.g.facts();
    let v = cx.d.view();
    let mut set = [0u8; MAX_SET];
    for si in 0..hi.min(facts.slots.len()) {
        if exempt::key(&free, &facts, &v, si).is_some_and(|k| g.has(k)) {
            put_bit(&mut set, si, true);
        }
    }
    set
}

/// Keeps `x` of the open choice: its bit is cleared, so the rest goes in the batch. In a linked
/// choice the rest goes even if an earlier choice kept it, and `x` goes if an earlier one did not
/// keep it.
pub(super) fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    x: usize,
) -> Result<(), StepError> {
    let g = open(cx, f)?.ok_or(StepError::OutOfRange)?;
    let of = members(cx, g);
    if !has(&of, x) {
        return Err(StepError::OutOfRange);
    }
    let was = Answers::of(cx, f);
    let mut set = was.set;
    let mut lost = false;
    if let Some(nth) = g.linked {
        let key = {
            let facts = cx.g.facts();
            let v = cx.d.view();
            sba_cand::legend_key(&facts, &v, x)
        };
        // An earlier choice `x` was in: its bit is still set if another legend was kept.
        walk(cx, &was.set, |o, _| {
            let before = o.seat == g.seat && o.linked.is_some_and(|k| k < nth);
            lost |= before && key.is_some_and(|k| o.has(k)) && has(&was.set, x);
            o.seat == g.seat && o.name == g.name
        })?;
        for y in bits(&of, 8 * MAX_SET) {
            put_bit(&mut set, y, true);
        }
        let count = (u16::from(g.seat) + 1) << 8 | (u16::from(nth) + 1);
        cx.set(f.at as usize + COUNT, 2, u64::from(count))?;
        // `x` stays kept if it was: the line above set every bit of the choice.
        lost &= !gx_state::mutant::on("legend-kept-after-it-lost");
    }
    put_bit(&mut set, x, lost);
    write(cx, f, &was.set, &set)
}

/// Writes the words of the 704.5j set that changed.
fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    was: &[u8; MAX_SET],
    set: &[u8; MAX_SET],
) -> Result<(), StepError> {
    let sb = cx.g.regions().slots.len() / 8;
    let base = f.at as usize + SETS + obj::LEGEND * sb;
    for (i, (now, then)) in set.chunks(8).zip(was.chunks(8)).enumerate().take(sb / 8) {
        if now != then {
            let w = now.iter().rev().fold(0u64, |a, &b| a << 8 | u64::from(b));
            cx.set(base + 8 * i, 8, w)?;
        }
    }
    Ok(())
}
/// Marks anew the live legends of `key` when `again`: the groups with two names keep their
/// existing behaviour, and a plain group with a choice open before the departure offers an object
/// that came back (CR 704.5j, 800.4a).
fn returned_marks<F: Fn(usize) -> Option<LegendKey>>(
    hi: usize,
    key: F,
    was: &[u8],
    live: u8,
    set: &mut [u8],
) {
    for si in 0..hi {
        let Some(k) = key(si) else { continue };
        let (mut total, mut linked, mut pending) = (0usize, false, 0usize);
        for y in 0..hi {
            let Some(k2) = key(y) else { continue };
            if y != si && !in_group(Some(k2), k) {
                continue;
            }
            total += 1;
            linked |= k2.0 >> 16 != 0;
            pending += usize::from(has(was, y));
        }
        // Engine point (CR 704.5j, 800.4a): wrong, a legend that came back after a departure is
        // not offered at the open choice.
        let returned = !gx_state::mutant::on("legend-returned-not-offered");
        if total >= 2 && (linked || (returned && pending >= 2 && live >> k.1 & 1 != 0)) {
            put_bit(set, si, true);
        }
    }
}

/// CR 704.5j, 800.4a: a seat that left between the gather and now (a
/// concession at a choice) can have ended a control effect that handed a
/// pending legend back to its owner, so the legend's group key is not the
/// gather's. The store controller still holds the gather's (it follows
/// layer 2 only where SBAs are checked, `follow::sync`): each pending legend
/// whose layer-2 controller differs leaves the set, and the members of its
/// new group join it when that group has two or more, so the group is open
/// and its controller chooses. The store controller then follows whenever a
/// legend moved, even when the set is unchanged (two legends returned
/// together), so this runs once per departure. Linked choices are made anew
/// after a departure ([`departed`]). A departure
/// can also take a member out of a group (it ceased or was exiled): a
/// pending legend left with no other of its name and controller leaves the
/// set, so no one-option choice is posed (F3), and so does one the rule no
/// longer applies to. Returns whether a batch the
/// follow proposed waits in a `Replace` frame now on top (CR 800.4c).
pub(super) fn regather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let (hi, mut set) = {
        let r = cx.g.regions();
        let sb = r.slots.len() / 8;
        let src = obj_set(r.frames, f, sb, obj::LEGEND);
        if src.iter().all(|&b| b == 0) {
            return Ok(false);
        }
        let mut set = [0u8; MAX_SET];
        if let Some(dst) = set.get_mut(..src.len()) {
            dst.copy_from_slice(src);
        }
        (usize::from(r.header.slot_high), set)
    };
    cx.pull(ViewId::Chars)?;
    let free = exempt::set(cx);
    let was = set;
    let again = cx.read(f.at as usize + COUNT, 2) == u64::from(AGAIN);
    let mut moved = false;
    let stays = gx_state::mutant::on("legend-pends-though-spared");
    let live = if again { cx.live_mask() } else { 0 };
    {
        let facts = cx.g.facts();
        let v = cx.d.view();
        let key = |si: usize| exempt::key(&free, &facts, &v, si);
        for si in bits(&was, hi) {
            let Some((s, k)) = facts.slots.get(si).zip(key(si)) else {
                // The rule is not about it now: a player's "doesn't apply" took it back in, or
                // it is no legend any more. Engine point: wrong, it stays pending and goes.
                put_bit(&mut set, si, stays);
                continue;
            };
            let group = (0..hi).filter(|&y| in_group(key(y), k));
            let two = group.clone().nth(1).is_some();
            if s.controller() != k.1 {
                moved = true;
                put_bit(&mut set, si, false);
                group.for_each(|y| put_bit(&mut set, y, two));
            } else if !two {
                put_bit(&mut set, si, false);
            }
        }
        if again {
            returned_marks(hi, key, &was, live, &mut set);
        }
    }
    if again {
        cx.set(f.at as usize + COUNT, 2, 0)?;
    }
    write(cx, f, &was, &set)?;
    if moved {
        crate::control::follow::sync(cx)
    } else {
        Ok(false)
    }
}
