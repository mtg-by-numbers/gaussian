//! `gx-scenario::run::engine::trigger_order`: the sources of the triggered
//! abilities a player is asked to order (CR 603.3b).

use super::{CoreEngine, Either, Game, Layout};
use crate::run::Refusal;
use gx_core::control::{DecisionKind, FrameKind, resolve};
use gx_core::legal::{class, class_of};
use gx_core::trigger::keyword::{ENLIST_PUMP, EXALTED_PUMP};
use gx_state::event::stack_word;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::zone;

impl CoreEngine {
    /// The source slot of each ability the pending trigger-order decision
    /// offers, in the order it offers them; empty when none is pending.
    pub fn trigger_order_sources(&mut self) -> Result<Vec<usize>, Refusal> {
        match &mut self.game {
            Some(Either::N2(g)) => g.trigger_order_sources(),
            Some(Either::N4(g)) => g.trigger_order_sources(),
            Some(Either::N8(g)) => g.trigger_order_sources(),
            None => Ok(Vec::new()),
        }
    }

    /// For each of [`Self::trigger_order_sources`], whether it is enlist's or exalted's pump
    /// (CR 702.83a, 702.154a): the keyword's ability, which its card prints before what else it does.
    pub fn trigger_order_pumps(&mut self) -> Result<Vec<bool>, Refusal> {
        match &mut self.game {
            Some(Either::N2(g)) => g.trigger_order_pumps(),
            Some(Either::N4(g)) => g.trigger_order_pumps(),
            Some(Either::N8(g)) => g.trigger_order_pumps(),
            None => Ok(Vec::new()),
        }
    }

    /// When a `Resolve` frame is ordering spell copies (CR 707.10d), returns
    /// the sole target object's slot (or `None` if not a single-object target)
    /// for each unplaced copy in the pending decision's offered order.
    pub fn copy_order_targets(&mut self) -> Result<Option<Vec<Option<usize>>>, Refusal> {
        match &mut self.game {
            Some(Either::N2(g)) => g.copy_order_targets(),
            Some(Either::N4(g)) => g.copy_order_targets(),
            Some(Either::N8(g)) => g.copy_order_targets(),
            None => Ok(None),
        }
    }
}

impl<G: Layout> Game<G> {
    fn trigger_order_sources(&mut self) -> Result<Vec<usize>, Refusal> {
        self.waiting_triggers(
            |source, _| usize::from(ObjRef::from_u32(source).slot),
            usize::MAX,
        )
    }

    fn trigger_order_pumps(&mut self) -> Result<Vec<bool>, Refusal> {
        self.waiting_triggers(
            |_, ability| matches!(ability, ENLIST_PUMP | EXALTED_PUMP),
            false,
        )
    }

    /// `read` of the source and ability of each trigger on offer to be ordered.
    fn waiting_triggers<T: Copy>(
        &mut self,
        read: impl Fn(u32, u16) -> T,
        gone: T,
    ) -> Result<Vec<T>, Refusal> {
        let Some(dec) = self
            .pending()?
            .filter(|d| d.kind == DecisionKind::TriggerOrder)
        else {
            return Ok(Vec::new());
        };
        let codes = self.legal_codes(&dec)?;
        let r = self.g.regions();
        Ok(codes
            .into_iter()
            .filter(|&c| class_of(c) == class::ORDER)
            .map(|c| {
                r.pending
                    .get((c & 0x00ff_ffff) as usize)
                    .map_or(gone, |p| read(p.source, p.ability))
            })
            .collect())
    }

    fn copy_order_targets(&mut self) -> Result<Option<Vec<Option<usize>>>, Refusal> {
        let Some(dec) = self
            .pending()?
            .filter(|d| d.kind == DecisionKind::TriggerOrder)
        else {
            return Ok(None);
        };
        let codes = self.legal_codes(&dec)?;
        let r = self.g.regions();
        let Some(f) = gx_core::control::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Resolve)
        else {
            return Ok(None);
        };
        let at = usize::from(f.at);
        let flags = r
            .frames
            .get(at + core::mem::offset_of!(FrameResolve, flags))
            .copied()
            .unwrap_or(0);
        if flags & resolve::flag::ORDERING == 0 {
            return Ok(None);
        }
        let aux_off = at + core::mem::offset_of!(FrameResolve, aux);
        let Some(aux_bytes) = r
            .frames
            .get(aux_off..aux_off + 4)
            .and_then(|s| s.try_into().ok())
        else {
            return Ok(None);
        };
        let n = (u32::from_le_bytes(aux_bytes) >> 16) as usize;
        let seg = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        let mut out = Vec::new();
        for c in codes.into_iter().filter(|&c| class_of(c) == class::ORDER) {
            let p = (c & 0x00ff_ffff) as usize;
            let target = n
                .checked_sub(1 + p)
                .and_then(|i| seg.get(i).copied())
                .and_then(|slot| r.slots.get(usize::from(slot)))
                .and_then(|s| {
                    let (first, len) = stack_word::run(s.targets_at)?;
                    (len == 1).then(|| r.targets.get(first)).flatten()
                })
                .map(|t| usize::from(t.slot));
            out.push(target);
        }
        Ok(Some(out))
    }
}
