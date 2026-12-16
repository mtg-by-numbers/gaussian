//! `gx-core::control::activate::costs::progress`: how far the cost stage has got,
//! for a seat's view of the decision (CR 602.2b, 601.2h).

use core::mem::offset_of;

use gx_state::store::d04_control_stack::FrameChoose;

use super::super::super::{FrameKind, FrameRef, choose};
use super::{OBJ, PART, power, tap};

/// How far an `Activate` frame at its cost stage has paid, for a reader of the
/// frame bytes (a policy's view): no rule reads it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Progress {
    /// The ability's source, as an object reference.
    pub source: u32,
    /// The ability's routine id.
    pub routine: u16,
    /// The leg being paid, an index into the ability's costs.
    pub leg: u8,
    /// The power tapped so far for a [`leg::TAP_POWER`] leg: the total of the
    /// picks its list holds, 0 before the first (CR 702.122a); no meaning for
    /// another leg.
    pub power: i16,
}

/// The [`Progress`] of the cost stage `f` of `frames` (`used` bytes in use)
/// is in, or of the `Choose` frame above it that is the pick list of its
/// power-sum leg ([`power`]); `None` for any other frame or stage.
pub fn progress(frames: &[u8], used: u16, f: FrameRef) -> Option<Progress> {
    let word = |at: usize| Some([*frames.get(at)?, *frames.get(at + 1)?]);
    let (a, list) = match f.kind {
        FrameKind::Choose => {
            let at = usize::from(f.at);
            let k = *frames.get(at + offset_of!(FrameChoose, ckind))?;
            let d = u16::from_le_bytes(word(at + offset_of!(FrameChoose, dest))?);
            let owed = i16::from_le_bytes(word(at + power::TOTAL)?);
            let a = crate::control::frame_at(frames, used, d)?;
            (a, (k & 0x0f == choose::kind::OBJECT).then_some(owed))
        }
        _ => (f, None),
    };
    if a.kind != FrameKind::Activate || a.pc != super::super::stage::COSTS {
        return None;
    }
    let at = usize::from(a.at);
    let part = *frames.get(at + PART)?;
    let source = frames.get(at + OBJ..at + OBJ + 4)?;
    Some(Progress {
        source: u32::from_le_bytes(source.try_into().ok()?),
        routine: u16::from_le_bytes(word(at + super::super::ABILITY)?),
        leg: part & 15,
        power: match list {
            Some(p) => p,
            None if part >> 4 == 0 => 0,
            None => i16::from_le_bytes(word(at + tap::TOTAL_AT)?),
        },
    })
}
