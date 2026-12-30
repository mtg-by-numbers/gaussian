//! `gx-core::control::step::ends`: the durations that end as a step does
//! (06 "Durations"): "until end of turn" with the cleanup's damage (CR
//! 514.2), "until end of combat" with the removals from combat (511.3), and
//! "until <step>" as a step begins.
//!
//! Each is one `CeEnd` batch per [`ce::watch`] call, after the rows the
//! stage staged first (`ClearDamage`, `DelayedEnd`, `ShieldEnd`, the combat
//! removals). A batch the staged rows fill leaves the records for the next
//! round, never dropped (B-F30, 329-F1); when the rounds run out with
//! records left, the step is a counted capacity stall. A batch that waits in
//! a `Replace` frame with records left resumes at the frame's `*_ENDS` pc
//! ([`rest`]), which ends only the records left: the rows staged first are
//! never proposed again (329-F2, CR 614.5).
//!
//! Cost: per round, two header compares while no record can end at the
//! point (the live counts, D-P3); otherwise a scan for a "for as long as you
//! control" record, a `chars` pull only when one is live, and one watch
//! walk. The fix adds one compare per round.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, status};
use gx_view::ce::{self, Point};
use gx_view::derive::{Buffer, Program, ViewId};

use super::{Ctx, GameStore, Proposed, StepError, combat, entry, full, propose, stage};
use crate::control::combat::require;
use crate::control::leave::{Ends, stage_shield_ends};

/// Rows of `CeEnd` for the records whose duration ends at `at` (06
/// "Durations"; AUDIT-w4 W4-16), from row `from` of `env.staged`; returns
/// the rows staged and whether every ending record fit.
fn stage_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
    at: Point,
) -> Result<(usize, bool), StepError> {
    // No live record that can end at `at` (the header's counts, D-P3):
    // neither `chars` nor the watch runs (#392).
    if !can_end(cx.g, at) {
        return Ok((0, true));
    }
    // Only "for as long as you control" reads `chars` (611.2b, D12; #392):
    // with no such record the view may stay stale, and the watch never
    // reads it for any other kind.
    if ce::reads_chars(&*cx.g) {
        cx.pull(ViewId::Chars)?;
    }
    let mut out = [0u16; ENDS];
    let room = cx.env.staged.len().saturating_sub(from).min(ENDS);
    let w = {
        let v = cx.d.view();
        let buf = out.get_mut(..room).unwrap_or(&mut []);
        let prog = cx.env.derive.prog;
        ce::watch(&*cx.g, &v, at, &|rec| outlasts_phasing(prog, rec), buf)
    };
    let mut n = 0;
    for &k in out.iter().take(w.written) {
        if waits_point(cx.g, k) {
            continue;
        }
        stage(cx, from + n, Event::new(K::CeEnd, 0).with_c(k as u32))?;
        n += 1;
    }
    Ok((n, w.total == w.written))
}

/// Whether `rec`, stored with a "for as long as" duration, is no such effect and goes on while the
/// permanent it tracks is phased out: the Ring-bearer designation, which ends only as the
/// permanent leaves or changes controller (CR 701.54a, 702.26d), and the haste of a creature cast by
/// suspend, "until you lose control of" it (CR 702.62a): the only haste given with that duration.
pub(crate) fn outlasts_phasing(prog: &dyn Program, rec: &CeRecord) -> bool {
    if rec.routine == ce::BUILTIN_RIOT_HASTE_ROUTINE {
        // Engine point (CR 702.26d): wrong, phasing out is a loss of control.
        return !gx_state::mutant::on("phasing-ends-suspend-haste");
    }
    // Engine point (CR 702.26d): wrong, it ends as well.
    !gx_state::mutant::on("phasing-ends-ring-bearer")
        && prog
            .part(rec.routine, rec.part)
            .is_some_and(|p| require::is_ring_bearer(&p))
}

/// Engine point (CR 702.26f): wrong, an effect on a phased-out permanent,
/// or that tracks one, waits for it to phase in rather than end. Debug builds only.
#[cold]
pub(crate) fn waits_point<G: EmitStore + ?Sized>(g: &mut G, k: u16) -> bool {
    if !gx_state::mutant::on("phased-out-effects-wait") {
        return false;
    }
    use gx_state::event::emit::dur;
    use gx_state::store::{ObjRef, resolve};
    let r = g.regions();
    let Some(rec) = r.ce.get(usize::from(k)) else {
        return false;
    };
    let source = matches!(
        rec.dur_kind,
        dur::WHILE_PHASED_IN
            | dur::WHILE_CONTROLLED
            | dur::WHILE_TAPPED
            | dur::WHILE_CONTROLLED_AND_TAPPED
    );
    [Some(rec.scope), source.then_some(rec.until)]
        .into_iter()
        .flatten()
        .filter_map(|o| resolve(r.slots, ObjRef::from_u32(o)))
        .filter_map(|si| r.slots.get(usize::from(si)))
        .any(|s| s.status & status::PHASED_OUT != 0)
}

/// Whether some live record can end at `at`, from the store header's two
/// counts alone (06 "Durations", D-P3; #392): a plain check ends only the
/// watched kinds (`ce_watch`), every named point the clock kinds too.
#[inline]
pub fn ce_can_end(clock: u16, watch: u16, at: Point) -> bool {
    watch != 0 || (clock != 0 && at != Point::Check)
}

#[inline]
fn can_end<G: GameStore>(g: &mut G, at: Point) -> bool {
    let r = g.regions();
    ce_can_end(r.header.ce_clock, r.header.ce_watch, at)
}

/// [`can_end`] for a turn that begins: a clock record can end there only as
/// this seat's "until your next turn" or "until the end of your next turn" (the
/// clock kinds `ends_at` matches at `TurnBegins`, CR 611.2b, 800.4m), or as a wait for the combat phase
/// of a seat that has left; known from the `ce` header's seat mask unless a
/// record was written since `ce` last built; a watched kind always can.
#[inline]
fn turn_can_end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    let r = cx.g.regions();
    let (clock, watch) = (r.header.ce_clock, r.header.ce_watch);
    if watch != 0 {
        return true;
    }
    if clock == 0 {
        return false;
    }
    let v = cx.d.view();
    ce::records_unseen(&v)
        || ce::next_turn_seats(&v) & 1u8.checked_shl(u32::from(seat)).unwrap_or(0) != 0
}

/// `CeEnd` rows one [`ce::watch`] call can return.
const ENDS: usize = 32;

/// Whether no row of a pool of `rows` rows is in use: every bit of its free
/// mask `free` below `rows` is set (CR 514.2, 611.2b; #392). A free mask is
/// padded to whole 64-row pairs of words (`gx_state::store::mask_words`)
/// and its padding bits are never set, so a test of whole words against
/// all ones never holds when `rows` is not a multiple of 64 (the S/4 `ce`
/// records and the S/16 shields at four seats). The whole words are folded
/// with one AND each and compared once, then the part word against its mask:
/// the scan runs at every state-based check (611.2b), so it has no branch
/// and no shift per word.
#[inline]
pub fn none_used(free: &[u32], rows: usize) -> bool {
    let Some((whole, rest)) = free.split_at_checked(rows / 32) else {
        return free.iter().fold(u32::MAX, |a, &w| a & w) == u32::MAX;
    };
    let part = (1u32 << (rows % 32)) - 1;
    whole.iter().fold(u32::MAX, |a, &w| a & w) == u32::MAX
        && rest.first().is_none_or(|&w| w & part == part)
}

/// Ends every duration that ends at `at`, one `CeEnd` batch per watch call,
/// calling again until the watch's `total` equals what it wrote (F11).
/// `true`: a batch waits in a `Replace` frame with records left past it; the
/// caller ends the rest once it pops ([`rest`]; an ended record is not live,
/// so the watch returns only the rest).
///
/// With no live record that can end at `at` nothing is staged and nothing
/// proposed, so the answer is `false` from the header's counts alone
/// ([`ce_can_end`]), here in the caller: the state-based check asks at every
/// priority (611.2b) and must not pay [`end_after`]'s frame for it.
///
/// A turn beginning also ends the seat's "until your next turn" shield rows
/// (07 "Shield lifetime", CR 611.2b), staged first so they ride the batch
/// the turn's `CeEnd` rows fill; the shield test runs on that point alone,
/// never at a state-based check.
#[inline]
pub fn end_durations<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    at: Point,
) -> Result<bool, StepError> {
    if let Point::TurnBegins(seat) = at {
        return end_turn_start(cx, f, seat).map(|(waits, _)| waits);
    }
    if !can_end(cx.g, at) {
        return Ok(false);
    }
    end_after(cx, f, 0, at)
}

/// [`end_durations`] for a turn that begins: its "until your next turn"
/// shield rows end first, in the batch its `CeEnd` rows fill, and with
/// neither a record that can end nor a used shield row nothing is staged at
/// all (the path runs at every turn start).
///
/// Returns `(waits, ended)`: as [`end_durations`], and whether any row (a
/// `CeEnd` or a shield end) was proposed; with none, no record ended, so no
/// control can have returned as the turn begins (CR 611.2b).
#[inline(never)]
pub fn end_turn_start<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    seat: u8,
) -> Result<(bool, bool), StepError> {
    let can = turn_can_end(cx, seat);
    let mut n = 0;
    if any_used(cx.g) {
        n = stage_shield_ends(cx, 0, Ends::TurnBegins(seat))?;
    }
    // CR 611.2a, 603.7: a delayed trigger "until your next turn" ends as that turn begins.
    let r = cx.g.regions();
    if !none_used(r.delayed_free, r.delayed.len()) {
        n = super::super::trigger::expire_until_turn(cx, n, seat)?;
    }
    // CR 611.2a, 500.1: a player rule "until your next turn" ends as that turn begins.
    n = stage_rule_ends(cx, n, Some(seat))?;
    if n == 0 && !can {
        return Ok((false, false));
    }
    end_rows(cx, f, n, Point::TurnBegins(seat))
}

/// CR 611.2a, 500.7: the effects made for the next turn of `seat`, which begins now, apply from here to the
/// end of this turn; asked once what ended as it began has, a change of control too. Each is written again in its place, with the set it locked and the timestamp it had
/// (CR 611.2c, 613.7b). The turn of a player who left does not begin: those end with it (CR 800.4m).
///
/// Cost: [`turn_can_end`] where nothing waits.
pub fn wake<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    match turn_can_end(cx, seat) {
        true => wake_all(cx, seat),
        false => Ok(()),
    }
}

/// [`wake`] where a record can wait for this turn.
#[cold]
#[inline(never)]
fn wake_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    if cx.live_mask() & 1u8.checked_shl(u32::from(seat)).unwrap_or(0) == 0 {
        return Ok(());
    }
    write_again(cx, |g, from| ce::wakes(g, seat, from))
}

/// Writes each record that `next` gives, from an index on, again in its place as what it gives, with the set it locked
/// and the timestamp it had (CR 611.2c, 613.7b).
fn write_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    next: impl Fn(&G, usize) -> Option<(usize, gx_state::store::d06_layers::CeRecord)>,
) -> Result<(), StepError> {
    use gx_state::event::emit::{CE_ADD_KEEP_TS, RECORD_WORDS, ce_scope, record_to_words};
    let (mut batch, mut from) = (None, 0);
    while let Some((k, now)) = next(&*cx.g, from) {
        let mut words = [0u16; RECORD_WORDS + 2 * crate::exec::effect::LOCKED_WORDS_MAX];
        record_to_words(&now, &mut words);
        let mut used = RECORD_WORDS;
        if let Some(s) = ce_scope::set(now.scope) {
            let r = cx.g.regions();
            let n = r.locked.len() / ce_scope::SETS as usize;
            let held = r.locked.get(s * n..(s + 1) * n).unwrap_or(&[]);
            let halves = held.iter().flat_map(|&w| [w as u16, (w >> 16) as u16]);
            for (to, half) in words.iter_mut().skip(used).zip(halves) {
                *to = half;
            }
            used += 2 * n;
        }
        let b = match batch {
            Some(b) => b,
            None => cx.batch()?,
        };
        batch = Some(b);
        cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])?;
        let add = Event::new(K::CeAdd, b).with_c(k as u32);
        let staged = words.get(..used).ok_or_else(|| full(used))?;
        cx.emit_with(&add.with_flags(CE_ADD_KEEP_TS), staged)?;
        from = k + 1;
    }
    Ok(())
}

/// CR 500.8, 611.2a: the effects made for the added combat phase that comes now, the one of `waiting`, apply from here
/// to its end as it `begins`, and end with it when it is skipped (CR 500.11).
#[cold]
#[inline(never)]
pub fn added_combat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    waiting: u32,
    begins: bool,
) -> Result<(), StepError> {
    if begins {
        return write_again(cx, |g, from| ce::wakes_in_combat(g, waiting, from));
    }
    let mut from = 0;
    while let Some((k, _)) = ce::wakes_in_combat(&*cx.g, waiting, from) {
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])?;
        from = k + 1;
    }
    Ok(())
}

/// CR 500.7, 611.2a: the effects made for the extra turn with `tag` apply from here to its end as
/// it `begins`, and end with it when it is skipped or dropped (CR 500.11, 800.4j).
#[cold]
#[inline(never)]
pub fn added_extra_turn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    tag: u32,
    begins: bool,
) -> Result<(), StepError> {
    if begins {
        return write_again(cx, |g, from| ce::wakes_in_extra_turn(g, tag, from));
    }
    let mut from = 0;
    while let Some((k, _)) = ce::wakes_in_extra_turn(&*cx.g, tag, from) {
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])?;
        from = k + 1;
    }
    Ok(())
}

/// Stages from row `n` a `LinkClear` for each player-rule row that lasts until
/// its seat's next turn (`marks::turn_rule::UNTIL_TURN`) and belongs to `seat`
/// (every seat for `None`); returns the new row count. One free-mask test with
/// no link row live.
fn stage_rule_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut n: usize,
    seat: Option<u8>,
) -> Result<usize, StepError> {
    let r = cx.g.regions();
    // Wrong on purpose under a mutant: the seat's turn beginning ends no rule.
    if none_used(r.links_free, r.links.len())
        || (seat.is_some() && gx_state::mutant::on("until-next-turn-rule-never-ends"))
    {
        return Ok(n);
    }
    let mut from = 0;
    loop {
        let r = cx.g.regions();
        let next = crate::marks::used_rows(r.links_free, r.links.len()).find(|&i| {
            i >= from
                && r.links.get(i).is_some_and(|rec| match seat {
                    Some(s) => crate::marks::turn_rule::ends_at_turn_start(rec, s),
                    None => crate::marks::turn_rule::lasts(rec),
                })
        });
        let Some(i) = next else {
            return Ok(n);
        };
        stage(cx, n, Event::new(K::LinkClear, 0).with_c(i as u32))?;
        n += 1;
        from = i + 1;
    }
}

/// Whether some row of the shield pool is in use: the free mask's used bits.
#[inline]
fn any_used<G: GameStore>(g: &G) -> bool {
    let (free, shields) = g.shields_live();
    !none_used(free, shields.len())
}

/// [`end_durations`] with `n` rows staged before the first `CeEnd` (514.2).
/// A round with no `CeEnd` ends the stage only when nothing was staged
/// before it: a batch the first rows filled leaves room in the next round.
#[inline(never)]
fn end_after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    n: usize,
    at: Point,
) -> Result<bool, StepError> {
    end_rows(cx, f, n, at).map(|(waits, _)| waits)
}

/// [`end_after`], also saying whether any row was proposed.
fn end_rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    mut n: usize,
    at: Point,
) -> Result<(bool, bool), StepError> {
    let mut proposed = false;
    for _ in 0..MAX_END_ROUNDS {
        let (k, all) = stage_ends(cx, n, at)?;
        let rows = n + k;
        proposed |= rows > 0;
        let waits = rows > 0 && propose(cx, f, rows)? == Proposed::Suspended;
        if waits || all || (k == 0 && n == 0) {
            return Ok((waits && !all, proposed));
        }
        n = 0;
    }
    // Records still live past every round: a counted stall, never a
    // duration that silently outlasts its end.
    Err(full(MAX_END_ROUNDS * ENDS))
}

/// Bound on [`end_after`]'s rounds: every live record, [`ENDS`] at a time,
/// plus the round the first rows may fill.
const MAX_END_ROUNDS: usize = 65;

/// The `*_ENDS` stage (`pc` `here`): a batch of the stage waited in a
/// `Replace` frame with records left; only they end now, then the frame
/// goes on at `next` (or stays here while a batch waits again).
pub(super) fn rest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    here: u16,
    next: u16,
    at: Point,
) -> Result<(), StepError> {
    cx.set_pc(f, next)?;
    if end_durations(cx, f, at)? {
        cx.set_pc(f, here)?;
    }
    Ok(())
}

/// CR 514.2: all damage is removed (phased-out permanents too) and "until end of turn"
/// effects end at once: `ClearDamage`, `DelayedEnd` (08 "Lifetimes"), `ShieldEnd` (07
/// "Shield lifetime") and `CeEnd` rows in one `act` batch. `true` as [`end_durations`].
pub(super) fn wear_off<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
) -> Result<bool, StepError> {
    // CR 702.171b: saddled ends with the "until end of turn" effects.
    crate::facts::clear_saddled(cx)?;
    let mut n = 0;
    // The header's damaged count (D-P3): with no slot damaged or marked,
    // the battlefield walk is skipped; otherwise it is as before.
    if cx.g.regions().header.damaged != 0 {
        let may_stay = cx.env.derive.prog.rare() & gx_prog::rare::WIDE_RULE != 0;
        if may_stay {
            cx.pull(ViewId::Chars)?;
        }
        let bf = zone::battlefield(cx.layout_seats());
        let mut i = 0;
        while let Some((o, st, _, dmg)) = entry(cx.g, bf, i) {
            i += 1;
            // Engine point (CR 703.4p): wrong, the cleanup removes no marked damage.
            if dmg == 0 && st & status::DEATHTOUCHED == 0 || gx_state::mutant::on("damage-kept") {
                continue;
            }
            if may_stay && stays_damaged(cx, usize::from(o.slot)) {
                continue;
            }
            stage(cx, n, Event::new(K::ClearDamage, 0).with_a(o.to_u32()))?;
            n += 1;
        }
    }
    n = super::super::trigger::expire_delayed(cx, n)?;
    n = stage_shield_ends(cx, n, Ends::Cleanup)?;
    // Wrong on purpose under a mutant: a rule "until your next turn" ends with this turn.
    if gx_state::mutant::on("until-next-turn-rule-ends-at-cleanup") {
        n = stage_rule_ends(cx, n, None)?;
    }
    n = stage_attack_row_ends(cx, n)?;
    let at = cleanup(cx.g);
    end_after(cx, f, n, at)
}

/// Whether a permanent says that the damage marked on the one in slot `si` isn't removed now (CR 101.2, 514.2). One
/// that is phased out says nothing (CR 702.26b). The caller has pulled `chars`.
#[cold]
#[inline(never)]
fn stays_damaged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    use gx_prog::player_rule::kind::DAMAGE_STAYS;
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    // Engine point (CR 514.2): wrong, the damage is removed all the same.
    !gx_state::mutant::on("damage-that-stays-is-removed")
        && crate::control::player_rules::names_object(prog, cx.g, &v, DAMAGE_STAYS, si)
}

/// The cleanup step of this turn, as a point where durations end.
pub(super) fn cleanup<G: GameStore>(g: &mut G) -> Point {
    Point::Cleanup(g.regions().turn_plan.turn_no)
}

/// CR 514.2, 611.2a: as the turn is cleaned up, the active seat's `ATTACK_NEXT_TURN`
/// rows end: they applied to this turn. Returns the new row count from `n`.
fn stage_attack_row_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut n: usize,
) -> Result<usize, StepError> {
    let r = cx.g.regions();
    // Wrong on purpose under a mutant: the row outlives its turn.
    if none_used(r.links_free, r.links.len()) || gx_state::mutant::on("attack-next-turn-never-ends")
    {
        return Ok(n);
    }
    let seat = super::active(cx.g);
    let mut from = 0;
    loop {
        let r = cx.g.regions();
        let next = crate::marks::used_rows(r.links_free, r.links.len()).find(|&i| {
            i >= from
                && r.links.get(i).is_some_and(|rec| {
                    crate::marks::turn_rule::is_attack_row(rec) && (rec.value & 7) as u8 == seat
                })
        });
        let Some(i) = next else {
            return Ok(n);
        };
        stage(cx, n, Event::new(K::LinkClear, 0).with_c(i as u32))?;
        n += 1;
        from = i + 1;
    }
}

/// CR 511.3, 702.154c: as the combat phase ends, clears [`marks::link::ENLISTED_BY`]
/// rows so a later combat phase in the same turn starts fresh.
fn stage_enlist_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut n: usize,
) -> Result<usize, StepError> {
    let r = cx.g.regions();
    if none_used(r.links_free, r.links.len()) || crate::control::combat::history::any_combat() {
        return Ok(n);
    }
    let mut from = 0;
    loop {
        let r = cx.g.regions();
        let next = crate::marks::used_rows(r.links_free, r.links.len()).find(|&i| {
            i >= from
                && r.links
                    .get(i)
                    .is_some_and(|rec| rec.link == crate::marks::link::ENLISTED_BY)
        });
        let Some(i) = next else {
            return Ok(n);
        };
        stage(cx, n, Event::new(K::LinkClear, 0).with_c(i as u32))?;
        n += 1;
        from = i + 1;
    }
}

/// CR 511.3: as the combat phase ends, every combatant is removed from
/// combat and "until end of combat" effects, shields among them, end, in one
/// batch through `act`.
pub(super) fn end_combat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
) -> Result<bool, StepError> {
    let n = combat::end_rows(cx, 0)?;
    let n = super::super::trigger::expire_combat(cx, n)?;
    let n = stage_shield_ends(cx, n, Ends::EndOfCombat)?;
    let n = stage_enlist_ends(cx, n)?;
    let at = super::combat_ends(cx.g);
    end_after(cx, f, n, at)
}
