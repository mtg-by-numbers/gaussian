//! The patches a batch's ceasing tokens and copies hold, kept alive across the
//! batch's `TriggerPend` rows (11 "Patch lifetime"; CR 603.10a, 608.2h, 800.4a).
//!
//! A `ZoneMove` that ceases a token or copy gives back the patch its `base`
//! names, and a patch with no holder is freed in that same fold. A trigger
//! pended by that move holds the patch again through its last-known image,
//! after the move: so a batch that ceases such an object (a seat's departure
//! does, 800.4a) first takes one reference on each patch ([`Held::take`],
//! `PatchRef` hold) and gives it back once its triggers are pended
//! ([`Held::release`]). A patch an image held stays; one none held is freed
//! by the release.
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md)
//! "Patch lifetime"; module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_state::event::emit::copy_val;
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{Cause, status};

use super::ActError;

/// Distinct patches one batch can hold; a batch naming more is a counted
/// capacity stall.
const MAX_HELD: usize = 8;

/// The patches a batch's ceasing rows name, each once.
pub(super) struct Held {
    ids: [u8; MAX_HELD],
    n: usize,
}

impl Held {
    /// The patch of every `ZoneMove` of cause `Cease` in `rows` whose object
    /// is a token or copy with one, read before the batch's rows fold.
    /// Nothing for a batch with no such row (one scan of `rows`).
    pub(super) fn take<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> Result<Self, ActError> {
        let mut held = Self {
            ids: [0; MAX_HELD],
            n: 0,
        };
        for ev in rows {
            if ev.kind != K::ZoneMove as u8 || ev.cause != Cause::Cease as u8 {
                continue;
            }
            let slots = g.regions().slots;
            let Some(s) =
                resolve(slots, ObjRef::from_u32(ev.a)).and_then(|i| slots.get(usize::from(i)))
            else {
                continue;
            };
            let id = if s.status & status::CARRIED != 0 {
                copy_val::patch(s.base)
            } else {
                0
            };
            if id == 0 || held.ids.iter().take(held.n).any(|&x| x == id) {
                continue;
            }
            let full = EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: held.n as u32 + 1,
                free: MAX_HELD as u32,
            });
            let at = held
                .ids
                .get_mut(held.n)
                .ok_or(ActError::Emit { row: 0, err: full })?;
            *at = id;
            held.n += 1;
        }
        Ok(held)
    }

    /// Whether the batch ceases nothing with a patch.
    pub(super) fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Takes (`release` false) or gives back (`release` true) one reference
    /// on each patch.
    pub(super) fn emit<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        &self,
        (g, d, log): (&mut G, &mut G::Derived, &mut L),
        batch: u16,
        release: bool,
    ) -> Result<(), ActError> {
        for &id in self.ids.iter().take(self.n) {
            let ev = Event::new(K::PatchRef, batch)
                .with_c(u32::from(id))
                .with_cause(u8::from(release));
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
        Ok(())
    }
}
