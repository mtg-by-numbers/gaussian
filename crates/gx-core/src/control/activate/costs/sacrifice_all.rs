//! `gx-core::control::activate::costs::sacrifice_all`: a sacrifice of a whole
//! set as a cost ([`spell_legs::SACRIFICE_ALL`], CR 602.2b, 601.2h, 701.21a).
//!
//! Every permanent the activator controls that passes the leg's filter goes to
//! its owner's graveyard in one batch through `act` (D4), the source with them
//! when it passes. Nothing is chosen, so no decision is posed, and an empty set
//! pays the leg. A permanent of the set that can't be sacrificed leaves the
//! whole cost unpayable (CR 118.3, 614.17b).
//!
//! Cost: only an ability with the leg reaches this module.

use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs;
use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::ViewId;

use super::super::super::combat::{SlotSet, members};
use super::super::super::step::{self, Proposed};
use super::super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::pick::{Who, each_unordered};
use super::{PART, Paid, discard_hand, moved};
use crate::control::activate::SLOT_WORDS;

/// The permanents the leg takes now.
fn set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> Result<SlotSet, StepError> {
    cx.pull(ViewId::Chars)?;
    let mut set: SlotSet = [0; SLOT_WORDS];
    each_unordered(cx, l, who, |slot| {
        if let Some(w) = set.get_mut(usize::from(slot) / 32) {
            *w |= 1 << (slot % 32);
        }
        true
    });
    Ok(set)
}

/// Whether `l` takes a whole set it cannot have: a discarded hand
/// ([`discard_hand`], CR 701.9a), or a sacrifice one permanent of which can't
/// happen (none at all pays). No other leg is short here.
pub(super) fn short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> bool {
    match l.kind {
        spell_legs::DISCARD_HAND => !discard_hand::payable(cx, who.0),
        // A view that cannot be pulled proves no prohibition.
        spell_legs::SACRIFICE_ALL => set(cx, l, who).is_ok_and(|set| {
            !members(&set, 0).all(|si| moved::sacrifice_payable(cx, who.0, si as u16))
        }),
        _ => false,
    }
}

/// Sacrifices the whole set as one batch and moves past the leg (`nx`).
pub(super) fn pay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (ab, l): (&Ability<'_>, &Leg),
    nx: u8,
) -> Result<Paid, StepError> {
    // CR 602.2b, 701.21a: the whole set, one batch, no decision.
    let who = super::who(cx, f, ab);
    let set = set(cx, l, who)?;
    cx.set(f.at as usize + PART, 1, u64::from(nx))?;
    let mut take = 0;
    for si in members(&set, 0) {
        // Engine point (CR 602.2b): wrong, "all" takes one, as a count of one does.
        if take > 0 && gx_state::mutant::on("sacrifice-all-takes-one") {
            break;
        }
        let r = cx.g.regions();
        let Some(s) = r.slots.get(si) else { continue };
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        };
        let to = pack_dest(zone::graveyard(usize::from(s.owner())), Pos::Top);
        let gone = Event::zone_move(0, o.to_u32(), to, Cause::Sacrifice);
        step::stage(cx, take, gone)?;
        take += 1;
    }
    Ok(match step::propose(cx, f.at, take)? {
        Proposed::Done(0) if take > 0 => Paid::Fail,
        _ => Paid::On(Flow::Continue),
    })
}
