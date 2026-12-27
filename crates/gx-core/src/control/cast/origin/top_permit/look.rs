//! `gx-core::control::cast::origin::top_permit::look`: the look at the top card
//! of the library that a static permission gives its seat (CR 401.5, 701.20).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::player_rule::{kind, permit};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::{Buffer, ViewId};

use super::Permits;
use crate::control::{Ctx, GameStore, StepError, player_rules};

/// The seats that look at the top card of their library now (CR 401.5, 701.20):
/// before a seat gets priority, each seat that has the permission
/// with the look bit learns the top card of its library, as a `LookAt` row to
/// that seat alone (the seat view and the blob redaction read the slot's
/// `known` mask, so they agree). A top card the seat already knows costs no
/// row; a program with no play permission pays one flag.
pub(in crate::control) fn look<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let r = cx.g.regions();
    let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let command = zone::segment(r.order, r.zones, r.index, zone::command(r.n));
    let given = player_rules::seats_have(prog, (r.ce, r.ce_free));
    let rules_mask = prog.card_masks().map(|m| m.player_rules);
    // Fast scan when card_masks is available and no copy exists: skips constructing
    // `Permits::NONE` when no battlefield permanent has any player rule.
    if let Some(bits) = rules_mask
        && !gx_view::chars::copies(cx.d.view().ce_orders)
    {
        let any = given
            || bf.iter().chain(command).any(|&si| {
                r.slots.get(usize::from(si)).is_some_and(|s| {
                    s.status & zone::status::PHASED_OUT == 0
                        && gx_view::ce::part::CardMasks::has(bits, s.card)
                })
            });
        if !any {
            return Ok(());
        }
    }
    let p = Permits::of(prog, cx.g, &cx.d.view(), None);
    let mut batch = None;
    for src in p
        .of_kind(kind::PLAY_FROM_TOP)
        .filter(|s| s.n & permit::LOOK != 0)
    {
        let r = cx.g.regions();
        let top = zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::library(usize::from(src.seat)),
        )
        .first()
        .and_then(|&s| r.slots.get(usize::from(s)).map(|x| (s, *x)));
        let Some((si, x)) = top else { continue };
        let bit = 1u32 << src.seat;
        if u32::from(x.known) & bit != 0 {
            continue;
        }
        // The wrong engine shows the card to every seat.
        let mask = if gx_state::mutant::on("permit-top-looked-by-all") {
            (1u32 << r.n) - 1
        } else {
            bit
        };
        let obj = ObjRef {
            slot: si,
            incarnation: x.incarnation,
        };
        let b = match batch {
            Some(b) => b,
            None => {
                let b = cx.batch()?;
                batch = Some(b);
                b
            }
        };
        cx.emit(&Event::new(K::LookAt, b).with_a(obj.to_u32()).with_b(mask))?;
    }
    Ok(())
}
