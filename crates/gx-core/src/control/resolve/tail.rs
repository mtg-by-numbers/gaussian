//! `gx-core::control::resolve::tail`: the `Resolve` frame's set tail and its
//! target LKI tail (04-frame-resolve-sets.toml, 04-frame-resolve-lki.toml;
//! 02 "Set registers", 05 "Modes and their targets"; CR 400.7, 608.2h).

use gx_state::event::emit::{COLLECT_NONE, MAX_SETS, set_tail};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;

use super::super::{Ctx, FrameRef, GameStore, StepError};

/// Whether the frame holds a tail (k > 0 or m > 0): its bytes beyond 56.
pub fn has_tail(f: FrameRef) -> bool {
    f.size as usize > FrameResolve::SIZE
}

/// First entry: the set tail's head (04-frame-resolve-sets.toml): `k` from
/// the routine's `regs` high nibble (at most [`MAX_SETS`]) and `collect`
/// none. The push zeroed the registers (02 "Set registers"). A frame whose
/// object has object-capable targets also carries the target LKI tail, whose
/// entry count (04-frame-resolve-lki.toml; CR 608.2h) is read back off the
/// pushed frame's size, not looked up again.
pub(super) fn init_tail<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    regs: u8,
) -> Result<(), StepError> {
    if !has_tail(f) {
        return Ok(());
    }
    let t = f.at as usize + FrameResolve::SIZE;
    let raw = usize::from(regs >> 4);
    let k = raw.min(MAX_SETS);
    cx.set(t + set_tail::K, 1, k as u64)?;
    cx.set(t + set_tail::COLLECT, 1, u64::from(COLLECT_NONE))?;
    // Bytes after the head and the `raw` set registers the push sized
    // are whole LKI entries (`lki_n`, the frame's m); 0 for a plain set tail.
    let slots = cx.g.regions().slots.len();
    let fixed = FrameResolve::SIZE + set_tail::SETS + raw * (slots / 8);
    let size = f.size as usize;
    if size > fixed {
        cx.set(t + set_tail::LKI_N, 1, ((size - fixed) / Lki::SIZE) as u64)?;
    }
    Ok(())
}
