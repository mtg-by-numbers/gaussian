//! `gx-core::control::choose::counter_kind`: the `OPTION` question whose options are the kinds
//! of counter on one object or player (CR 122.1, 608.2d).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//!
//! Posed by `exec::choice::counter_kind`, and for a cost by `activate::costs::counters::kinds`, over the
//! source of the activation below or the permanent picked ([`cost::OF_COST`], [`cost::OF_PICK`]). The frame names the register of its destination
//! `Resolve` frame that holds the object or player, and the kinds are read from there each time,
//! so a saved, undone or forked game, which holds the same counters, lists the same kinds. They
//! stand in the order of their ids, each as `CHOOSE | id`, so any number of kinds is listed (a
//! counter id is one byte). `SET` holds, until the answer, those that can't be picked
//! ([`crate::exec::open_kinds`]).
//!
//! One thing can happen while the question is open: a player leaves the game. When the object or
//! player goes with them there is no kind left ([`any`]), and the question ends with no answer
//! (CR 608.2d, 800.4a). A chooser who leaves takes the ability with them.
//!
//! Cost: cold; runs only while such a question is open.

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{DEST, SET};
use crate::control::activate::counter_kinds as cost;
use crate::control::{Ctx, GameStore, StepError, resolve};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The kinds the question at `at` offers and how many: those on what register `on` holds that can
/// be picked.
fn kinds<G: EmitStore + ?Sized>(g: &mut G, at: usize, on: u8) -> ([u8; 256], usize) {
    let mut out = [0u8; 256];
    if on >= cost::OF_PICK {
        let barred = g.regions().frames.get(at + SET).copied().unwrap_or(0);
        let f = g.regions().frames.get(at + DEST..at + DEST + 2);
        let f = f.and_then(|b| <[u8; 2]>::try_from(b).ok());
        let n = f.map_or(0, |f| {
            cost::left(
                g,
                (usize::from(u16::from_le_bytes(f)), on),
                barred,
                &mut out,
            )
        });
        return (out, n);
    }
    let dest = g.regions().frames.get(at + DEST..at + DEST + 2);
    let dest = dest.and_then(|b| <[u8; 2]>::try_from(b).ok());
    let o = dest.and_then(|d| resolve::reg_value(g, u16::from_le_bytes(d), on));
    let mut there = [0u8; 256];
    let held = o.map_or(0, |o| crate::exec::kinds_of(g, o, &mut there));
    let barred = g.regions().frames.get(at + SET).copied().unwrap_or(0);
    let open = crate::exec::open_kinds(there.get(..held).unwrap_or(&[]), barred);
    let n = (out.iter_mut().zip(open)).map(|(o, k)| *o = k).count();
    (out, n)
}

/// Whether there is a kind to choose still.
pub(super) fn any<G: EmitStore + ?Sized>(g: &mut G, at: usize, on: u8) -> bool {
    kinds(g, at, on).1 > 0
}

/// The legal list: `CHOOSE | id` for each kind there, ascending, and no `DONE`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    on: u8,
    sink: &mut Sink,
) {
    let (kinds, n) = kinds(cx.g, at, on);
    for &k in kinds.iter().take(n) {
        if !sink.push(code(class::CHOOSE, u32::from(k))) {
            return;
        }
    }
}

/// The kind `action` names; a kind that is not there is refused.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    on: u8,
    action: u32,
) -> Result<u8, StepError> {
    let (kinds, n) = kinds(cx.g, at, on);
    let id = arg_of(action);
    kinds
        .iter()
        .take(n)
        .copied()
        .find(|&k| class_of(action) == class::CHOOSE && u32::from(k) == id)
        .ok_or(StepError::OutOfRange)
}
