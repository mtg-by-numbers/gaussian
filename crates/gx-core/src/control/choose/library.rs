//! `gx-core::control::choose::library`: the library family's `Choose` kind
//! ([`super::kind::LIBRARY`]): cards found by a search, a scry or surveil split (CR 701.23, 701.22).
//!
//! A stub, reached from the kind table in `choose.rs` (`family!`): no slot
//! is a candidate, its picks are not answers ([`ANSWERS`]), and no
//! destination takes a pick or an answer yet (`Unbuilt`). The library family
//! brief fills this file alone. Nothing pushes a frame of this kind yet.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::View;

use super::Pick;
use crate::control::{Ctx, FrameKind, GameStore, StepError};

/// Whether the kind's picks are answers (yes or no, as `kind::YES_NO`)
/// rather than objects; false until the family says so.
pub(super) const ANSWERS: bool = false;

/// Whether slot `i` is a candidate for `seat`: none yet.
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick of `seat` becomes at a destination of kind
/// `dest`: none is built yet.
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// Hands `seat`'s answer to the destination frame at `dest` (register
/// `reg`): none takes one yet.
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
