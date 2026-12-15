//! `gx-core::act::tally::created`: the tokens-created tally (CR 111.2, 500.4;
//! `TOKENS_CREATED`, id 19), written for a program that reads it.

use super::Pre;
use crate::act::entering::own::create_owner;
use gx_state::event::{EmitStore, Event};
use gx_state::zone;

/// CR 111.2: a token created counts once for the player the instruction names
/// (its creator), whoever it enters under. A copy of a permanent spell becomes
/// a token as it resolves, with another cause: nobody created it (CR 608.3f,
/// 707.10f).
#[cold]
#[inline(never)]
pub(super) fn tally<G: EmitStore>(g: &mut G, ev: &Event, si: Option<u16>, pre: &mut Pre<'_>) {
    let own = if ev.cause == zone::Cause::Create as u8
        && ev.flags() & gx_state::event::emit::CREATE_TOKEN != 0
    {
        usize::from(create_owner(ev))
    } else if ev.cause == zone::Cause::Resolve as u8
        && gx_state::mutant::on("tokens-created-counts-spell-copies")
        && let Some(s) = si.and_then(|si| g.regions().slots.get(usize::from(si)))
        && s.status & zone::status::COPY != 0
    {
        // Engine point: a resolving copy of a permanent spell is counted.
        usize::from(s.owner())
    } else {
        return;
    };
    // Engine point: only the first token of a batch is counted.
    if gx_state::mutant::on("tokens-created-first-of-a-batch")
        && pre.tokens_created.get(own).is_some_and(|c| *c > 0)
    {
        return;
    }
    if let Some(c) = pre.tokens_created.get_mut(own) {
        *c = c.saturating_add(1);
        pre.any = true;
    }
}
