//! `gx-core::control::choose::name`: the card-name `Choose` kind
//! ([`super::kind::NAME`]): choosing a card name for `CHOOSE_VALUE` (CR 201.4,
//! CR 101.3, CR 608.2d, CR 800.4a).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! `CHOOSE_VALUE` (`exec::choice::name`) suspends the `Resolve` frame and
//! pushes a frame of this kind above it. The legal list has `S + U` ascending
//! `CHOOSE | idx` codes with no `DONE` (`min = max = 1`): `S` shortlist entries
//! from `Program::choosable_names()` (cards present in the game, ascending name
//! id), followed by `U = Program::name_count()` universe entries, one per name
//! id `1..=U` in release table order (id 0 is the "no name" sentinel and is never offered; CR 201.4). Duplicates between the two ranges are
//! harmless (two codes, one outcome). Candidates need no bitset and no copy:
//! the enumerator pushes `0..S + U` lazily as one `Sink::push_range`
//! run (O(1), however large the universe), so `Sink::nth(i)` stops at entry `i`. With `S + U == 0` the choice is skipped
//! and the destination register stays 0 (CR 101.3).
//!
//! [`answer`] keeps the chosen index in the frame's pick set; [`deliver_picks`]
//! delivers `choosable_names()[idx]` for `idx < S` and `idx - S + 1` otherwise as a
//! plain `u32` name id into register `reg` of the destination `Resolve` frame
//! through `resolve::put_reg` (the same path `choose::flow` uses). A seat that
//! left before answering delivers nothing and the register stays 0 (CR 800.4a).
//!
//! Cost: cold; runs only when a routine poses `CHOOSE_VALUE`.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::{DEST, PICKED, Pick, REG, SEAT, SET, byte, has};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// A card name is an answer, not an object: `DONE` is never legal.
pub(super) const ANSWERS: bool = true;

/// Whether slot `i` is a candidate for `seat`: never (a card name names no
/// object).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick becomes: none (a card name is delivered into a
/// register by [`deliver_picks`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// A yes or no answer: none (a card name is delivered by [`deliver_picks`]).
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: Pick,
) -> Result<(), StepError> {
    let _ = (seat, reg, pick);
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// The most entries a `NAME` list can have: `Decision.count` is a u16 and
/// `u16::MAX` means no list (`legal::set_tag`). Past it the pose is a counted
/// capacity stall (`control::pose`); the universe is never cut (CR 201.4).
/// The release guard is `gx-bench`'s `name_universe` test.
pub const NAME_MAX: u32 = u16::MAX as u32 - 1;

/// The shortlist is distinct names of cards in the game: at most the slots.
const _: () = assert!((gx_state::store::n8::S as u32) < NAME_MAX);

/// Total legal actions for a `NAME` choice: `S = choosable_names().len()`
/// shortlist entries followed by `U = name_count()` table entries, exact and
/// never truncated. A total past [`NAME_MAX`] stalls the pose.
#[cold]
#[inline(never)]
pub(crate) fn total(prog: &dyn gx_view::ce::part::Program) -> u32 {
    let s = u32::try_from(prog.choosable_names().len()).unwrap_or(u32::MAX);
    s.saturating_add(prog.name_count())
}

/// The legal list of a `NAME` frame: `S + U` ascending `CHOOSE | idx` codes
/// (`0..S` shortlist, `S..S + U` name ids `0..U`), with no `DONE`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    sink: &mut Sink,
) {
    let len = total(cx.env.derive.prog);
    // One contiguous run: `CHOOSE | idx` is `CHOOSE | 0` plus `idx`.
    sink.push_range(code(class::CHOOSE, 0), len);
}

/// Answers frame `f` with `action`: `CHOOSE | idx` for `idx < S + U` records
/// `idx` in the pick set and counts the pick; anything else (including `DONE`)
/// is out of range.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let idx = arg_of(action);
    let len = total(cx.env.derive.prog);
    if class_of(action) != class::CHOOSE || idx >= len {
        return Err(StepError::OutOfRange);
    }
    let at = usize::from(f.at);
    cx.set(at + SET, 4, u64::from(idx))?;
    cx.set(at + PICKED, 1, 1)
}

/// Delivers `choosable_names()[idx]` (for `idx < S`) or `idx - S` (for
/// `S <= idx < S + U`) into register `reg` of the destination `Resolve` frame
/// through `resolve::put_reg`. A seat that left before answering (CR 800.4a)
/// or an empty name space (`S + U == 0`, CR 101.3) delivers nothing and the
/// register stays 0. Any other destination is `Unbuilt`.
pub(super) fn deliver_picks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    let dest = cx.read(at + DEST, 2) as u16;
    let seat = byte(cx.g, at + SEAT);
    let reg = byte(cx.g, at + REG);
    let kind = cx.frame(dest).ok_or(StepError::BadFrame(dest))?.kind;
    if kind != FrameKind::Resolve {
        return Err(StepError::Unbuilt(kind));
    }
    if !has(cx.live_mask(), seat) || byte(cx.g, at + PICKED) == 0 {
        return Ok(());
    }
    let idx = cx.read(at + SET, 4) as u32;
    let prog = cx.env.derive.prog;
    let names = prog.choosable_names();
    let name_id = if let Some(&id) = names.get(idx as usize) {
        id
    } else if let Some(off) = idx.checked_sub(names.len() as u32)
        && off < prog.name_count()
    {
        off + 1
    } else {
        return Ok(());
    };
    crate::control::resolve::put_reg(cx, dest, reg, name_id)
}
