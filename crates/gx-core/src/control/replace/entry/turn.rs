//! Transform-time choice helper for `Replace(ENTRY)` (CR 701.27i, 614.12a).

use gx_state::event::emit::frame;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::{Buffer as _, ViewId};

use super::super::{Ctx, FrameKind, FrameRef, GameStore};

/// Chooser for an "as this transforms, choose ..." mark: the permanent's controller.
pub(super) fn seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    slot: usize,
    me: u32,
) -> Option<u8> {
    if gx_state::mutant::on("turn-choice-asks-proposer") {
        if f.below != frame::NONE_BELOW
            && let Some(below) = cx.frame(f.below)
            && below.kind == FrameKind::Resolve
        {
            return Some(cx.read(below.at as usize + crate::control::resolve::CTL, 1) as u8);
        }
        return Some(crate::control::step::active(cx.g));
    }
    if cx
        .env
        .derive
        .pull(&*cx.g, &mut *cx.d, ViewId::Chars)
        .is_ok()
        && let Some(ctl) = chars::controller_at(&cx.d.view(), slot)
    {
        return Some(ctl);
    }
    crate::act::entering::chosen::chooser(cx.g, me)
}
