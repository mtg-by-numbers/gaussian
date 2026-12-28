//! `gx-core::control::leave::walk`: a departure's slot walks (13 "Leave",
//! CR 800.4a): the owned objects that cease, whether a leaver holds
//! another's permanent (800.4a's "then"), and what a leaver still controls.
//! Each walk stops at the store's slot high-water mark (`Facts::slot_high`):
//! every slot past it is a never-used free slot (#466).
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md)
//! "Leave"; module map row in
//! [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::event::emit::revealed_at_end;
use gx_state::event::{Event, EventKind};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ending, GameStore, Leavers, Place, Rows, StepError, obj_u32, seat_in};

/// Whether zone `z` is one of seat `s`'s own zones (library, hand, graveyard).
fn own_zone(z: u8, s: u8) -> bool {
    let s = usize::from(s);
    z == zone::library(s) || z == zone::hand(s) || z == zone::graveyard(s)
}

/// Whether slot `s` is an ability on the stack (`PushAbility` gave it a
/// source; a spell has none).
fn ability(s: &gx_state::store::d01_store_identity_zones::Slot) -> bool {
    s.stack_source != 0
}

/// Engine point (CR 702.26k): wrong, a phased-out permanent stays in the
/// game when its owner leaves. Debug builds only.
#[cold]
fn stays_point(s: &gx_state::store::d01_store_identity_zones::Slot) -> bool {
    gx_state::mutant::on("phased-out-stays-on-leaving")
        && s.status & gx_state::zone::status::PHASED_OUT != 0
}

/// Whether the object in slot `si` is a card that is revealed as it leaves with its owner (CR 708.9,
/// 702.143f). A token or a copy has no card to show.
pub(super) fn revealed(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    si: usize,
    links: (&[LinkedAbilityRecord], &[u32]),
    n: usize,
) -> bool {
    revealed_at_end(slots, si, links, n)
        && slots
            .get(si)
            .is_some_and(|s| s.status & (zone::status::TOKEN | zone::status::COPY) == 0)
}

/// The move of card, token or copy `obj` (slot `s`, a game of `n` seats) as a player leaves (CR 800.4a): it
/// ceases to exist when that player owns it (`owned`) or it is a token or copy on the stack, else, being
/// another's and still under their control, it is exiled. A card that is `revealed` by that ([`revealed`])
/// is named by the move that ends it, as its slot is empty after it.
pub(super) fn goes(
    s: &gx_state::store::d01_store_identity_zones::Slot,
    obj: u32,
    n: usize,
    (owned, revealed): (bool, bool),
) -> Event {
    let not_card =
        s.zone == zone::stack(n) && s.status & (zone::status::TOKEN | zone::status::COPY) != 0;
    if owned || not_card {
        let card = if revealed { u32::from(s.card) } else { 0 };
        Event::zone_move(0, obj, pack_dest(zone::NONE, Pos::Top), Cause::Cease).with_b(card)
    } else {
        Event::zone_move(0, obj, pack_dest(zone::exile(n), Pos::Top), Cause::Leave)
    }
}

impl Leavers {
    pub(super) fn here(
        &self,
        s: &gx_state::store::d01_store_identity_zones::Slot,
        i: usize,
    ) -> bool {
        s.zone != zone::NONE && !self.held.has(i)
    }

    /// 800.4a, first step: every object a leaver owns ceases to exist; at
    /// most `limit` rows, in `place`.
    pub(super) fn owned<G: GameStore>(
        &self,
        g: &G,
        rows: &mut Rows<'_>,
        place: Place,
        limit: usize,
    ) -> Result<(), StepError> {
        let f = g.facts();
        let mut left = limit;
        for (i, s) in f.slots.iter().enumerate().take(f.slot_high) {
            if left == 0 {
                break;
            }
            let at = if own_zone(s.zone, s.owner()) {
                Place::Own
            } else {
                Place::Shared
            };
            // An ability on the stack has no owner (CR 113.8): it is not
            // here; [`Leavers::controlled`] takes the leavers' (F3).
            if self.here(s, i)
                && !ability(s)
                && seat_in(self.mask, s.owner())
                && at == place
                && !stays_point(s)
            {
                let shown = revealed(f.slots, i, (f.links, f.links_free), f.n);
                rows.push(goes(s, obj_u32(i, s.incarnation), f.n, (true, shown)))?;
                left -= 1;
            }
        }
        Ok(())
    }

    /// Whether a leaver controls (layer 2) a permanent or spell it does not
    /// own: the only departure that can need 800.4a's second batch. One
    /// pass over the live slots, on a departure only.
    pub(super) fn holds<G: GameStore>(&self, g: &G, d: &G::Derived) -> bool {
        use gx_view::derive::Buffer;
        let v = d.view();
        let f = g.facts();
        f.slots.iter().enumerate().take(f.slot_high).any(|(i, s)| {
            self.here(s, i)
                && !ability(s)
                && !seat_in(self.mask, s.owner())
                && seat_in(
                    self.mask,
                    gx_view::chars::get(&v, i).map_or(s.controller(), |e| e.controller()),
                )
        })
    }

    /// 800.4a, third step: what a leaver still controls is exiled, or
    /// ceases to exist when it is a token or copy on the stack. "Still
    /// controls" is the layer-2 controller, read (`chars`) after the
    /// leaver's control effects ended in an earlier batch when there were
    /// any ([`super::stage_steps`]). A leaver's ability leaves by `PopStack`
    /// (cause `Cease`), which releases its LKI rows and its state-trigger
    /// mark (D17, CR 603.8; B-F13).
    pub(super) fn controlled<G: GameStore>(
        &self,
        g: &G,
        d: &G::Derived,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
        ending: &Ending,
    ) -> Result<(), StepError> {
        use gx_view::derive::Buffer;
        let f = g.facts();
        let v = d.view();
        for (i, s) in f.slots.iter().enumerate().take(f.slot_high) {
            if !self.here(s, i) {
                continue;
            }
            // An ability a leaver controls ceases to exist (800.4a; no
            // owner, CR 113.8); another seat's stays (F3).
            if ability(s) {
                if seat_in(self.mask, s.controller()) {
                    rows.push(
                        Event::new(EventKind::PopStack, 0)
                            .with_a(obj_u32(i, s.incarnation))
                            .with_cause(Cause::Cease as u8),
                    )?;
                }
                continue;
            }
            if seat_in(self.mask, s.owner()) {
                continue;
            }
            let ctl = gx_view::chars::get(&v, i).map_or(s.controller(), |e| e.controller());
            let obj = obj_u32(i, s.incarnation);
            if !seat_in(self.mask, ctl) || self.returns(g, prog, obj, ending) {
                continue;
            }
            rows.push(goes(s, obj, f.n, (false, false)))?;
        }
        Ok(())
    }
}
