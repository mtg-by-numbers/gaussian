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
//! [`answer`] keeps the chosen name's id in the frame's pick set: `choosable_names()[idx]` for
//! `idx < S` and `Program::numbered_name(idx - S + 1)` otherwise. [`deliver_picks`]
//! delivers it into register `reg` of the destination `Resolve` frame and keeps it on the
//! resolving object as its chosen name (CR 607.2; `chosen::keep`). A seat that
//! left before answering delivers nothing and the register stays 0 (CR 800.4a).
//!
//! A restricted choice ("choose a nonland card name", CR 201.4a) lists the codes whose card is
//! allowed by the rule ([`gx_prog::chosen::NAME_RULES`]); every code keeps its number. The rule is
//! in the frame's `filter` field for a resolution ([`set_rule`]), in the face's entry for a
//! permanent that enters (CR 614.1c; [`replace::entry_except`](crate::control::replace)). An entry
//! choice is answered in the `Replace` frame by `choose::chosen`, with the frame's pick, a name id.
//!
//! Cost: cold; runs only when a card name is chosen.

use gx_prog::chosen::{NAME_RULES, kind as kept};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Program, View};

use super::{DEST, FILTER, PICKED, Pick, REG, SEAT, SET, byte, has};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The basic supertype in a face's supertypes (CR 205.4a).
const BASIC: u8 = 1;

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

/// The name id option `idx` names: `choosable_names()[idx]` for `idx < S`, else that of table
/// entry `idx - S + 1` ([`Program::numbered_name`], CR 201.2a).
fn id_of(prog: &dyn Program, idx: u32) -> Option<u32> {
    let names = prog.choosable_names();
    if let Some(&id) = names.get(idx as usize) {
        return Some(id);
    }
    let off = idx.checked_sub(names.len() as u32)?;
    (off < prog.name_count()).then(|| prog.numbered_name(off + 1))
}

/// The name id option `idx` names if rule `rule` allows it, read against the card that has the
/// name, not against what it is in play (CR 201.4a).
fn allowed(prog: &dyn Program, rule: u8, idx: u32) -> Option<u32> {
    let id = id_of(prog, idx)?;
    if rule == 0 {
        return Some(id);
    }
    let (r, f) = (NAME_RULES.get(usize::from(rule))?, prog.named_face(id)?);
    r.allows(f.types, f.supertypes & BASIC != 0).then_some(id)
}

/// Whether rule `rule` leaves a name to choose (CR 101.3).
pub(crate) fn any(prog: &dyn Program, rule: u8) -> bool {
    (0..total(prog)).any(|i| allowed(prog, rule, i).is_some())
}

/// The rule of the name choice in the frame at `at` (module docs), 0 for any name.
pub(super) fn rule<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> u8 {
    let dest = cx.read(at + DEST, 2) as u16;
    match cx.frame(dest) {
        Some(g) if g.kind == FrameKind::Replace => {
            crate::control::replace::entry_except(cx, g, kept::NAME).unwrap_or(0)
        }
        _ => cx.read(at + FILTER, 2) as u8,
    }
}

/// Records rule `rule` in the `NAME` frame at `at` of a resolution.
pub(crate) fn set_rule<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    rule: u8,
) -> Result<(), StepError> {
    cx.set(usize::from(at) + FILTER, 2, u64::from(rule))
}

/// The legal list of a `NAME` frame: `S + U` ascending `CHOOSE | idx` codes
/// (`0..S` shortlist, `S..S + U` name ids `0..U`), with no `DONE`; those its rule allows.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let rule = rule(cx, usize::from(f.at));
    let prog = cx.env.derive.prog;
    let len = total(prog);
    if rule == 0 {
        // One contiguous run: `CHOOSE | idx` is `CHOOSE | 0` plus `idx`.
        sink.push_range(code(class::CHOOSE, 0), len);
        return;
    }
    for i in (0..len).filter(|&i| allowed(prog, rule, i).is_some()) {
        if !sink.push(code(class::CHOOSE, i)) {
            return;
        }
    }
}

/// Answers frame `f` with `action`: `CHOOSE | idx` for `idx < S + U` records
/// the id of that name in the pick set and counts the pick; anything else (including `DONE`, and
/// a name its rule does not allow) is out of range.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    let rule = rule(cx, at);
    let id = (class_of(action) == class::CHOOSE)
        .then(|| allowed(cx.env.derive.prog, rule, arg_of(action)))
        .flatten()
        .ok_or(StepError::OutOfRange)?;
    cx.set(at + SET, 4, u64::from(id))?;
    cx.set(at + PICKED, 1, 1)
}

/// Delivers the chosen name's id into register `reg` of the destination `Resolve` frame and onto
/// the resolving object (`chosen::keep`). A seat that left before answering (CR 800.4a)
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
    let id = u16::try_from(cx.read(at + SET, 4))
        .ok()
        .filter(|&id| id != 0);
    super::chosen::keep(cx, dest, reg, (kept::NAME, id))
}
