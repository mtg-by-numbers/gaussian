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

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::ce::{self, Point};
use gx_view::derive::{Buffer, ViewId};

use super::{Ctx, GameStore, Proposed, StepError, combat, entry, full, propose, stage};

/// Rows of `CeEnd` for the records whose duration ends at `at` (06
/// "Durations"; AUDIT-w4 W4-16), from row `from` of `env.staged`; returns
/// the rows staged and whether every ending record fit.
fn stage_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
    at: Point,
) -> Result<(usize, bool), StepError> {
    // No live record that can end at `at` (the header's counts, D-P3):
    // neither `chars` nor the watch runs (REVIEW-main-1b83484 F35; #392).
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
        ce::watch(&*cx.g, &v, at, buf)
    };
    for (i, &k) in out.iter().take(w.written).enumerate() {
        stage(cx, from + i, Event::new(K::CeEnd, 0).with_c(k as u32))?;
    }
    Ok((w.written, w.total == w.written))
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
    let [clock, watch] = &r.ce_live;
    ce_can_end(**clock, **watch, at)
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
#[inline]
pub fn end_durations<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    at: Point,
) -> Result<bool, StepError> {
    if !can_end(cx.g, at) {
        return Ok(false);
    }
    end_after(cx, f, 0, at)
}

/// [`end_durations`] with `n` rows staged before the first `CeEnd` (514.2).
/// A round with no `CeEnd` ends the stage only when nothing was staged
/// before it: a batch the first rows filled leaves room in the next round.
#[inline(never)]
fn end_after<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    mut n: usize,
    at: Point,
) -> Result<bool, StepError> {
    for _ in 0..MAX_END_ROUNDS {
        let (k, all) = stage_ends(cx, n, at)?;
        let rows = n + k;
        let waits = rows > 0 && propose(cx, f, rows)? == Proposed::Suspended;
        if waits || all || (k == 0 && n == 0) {
            return Ok(waits && !all);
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
    let mut n = 0;
    // The header's damaged count (D-P3): with no slot damaged or marked,
    // the battlefield walk is skipped; otherwise it is as before.
    if *cx.g.regions().damaged != 0 {
        let bf = zone::battlefield(cx.layout_seats());
        let mut i = 0;
        while let Some((o, st, _, dmg)) = entry(cx.g, bf, i) {
            i += 1;
            if dmg == 0 && st & status::DEATHTOUCHED == 0 {
                continue;
            }
            stage(cx, n, Event::new(K::ClearDamage, 0).with_a(o.to_u32()))?;
            n += 1;
        }
    }
    n = super::super::trigger::expire_delayed(cx, n)?;
    n = super::super::leave::stage_shield_ends(cx, n)?;
    end_after(cx, f, n, Point::Cleanup)
}

/// CR 511.3: as the combat phase ends, every combatant is removed from
/// combat and "until end of combat" effects end, in one batch through `act`.
pub(super) fn end_combat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
) -> Result<bool, StepError> {
    let n = combat::end_rows(cx, 0)?;
    end_after(cx, f, n, Point::EndOfCombat)
}
