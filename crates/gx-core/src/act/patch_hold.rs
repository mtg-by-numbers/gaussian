//! The patches a batch's ceasing tokens and copies hold, kept alive across the
//! batch's `TriggerPend` rows (11 "Patch lifetime"; CR 603.10a, 608.2h, 800.4a).
//!
//! A `ZoneMove` that ceases a token or copy gives back the patch its `base`
//! names, and a patch with no holder is freed in that same fold. A trigger
//! pended by that move holds the patch again through its last-known image,
//! after the move: so a batch that ceases such an object (a seat's departure
//! does, 800.4a) first takes one reference on each patch ([`hold`],
//! `PatchRef` hold) and gives it back once its triggers are pended
//! ([`Held::emit`]). A patch an image held stays; one none held is freed
//! by the release.
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md)
//! "Patch lifetime"; module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_state::event::emit::copy_val;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{Cause, status};

use super::ActError;

/// The patches a batch's ceasing rows name: one bit per patch id (ids are
/// `u8`, so four words cover the whole pool), so a batch holds any number of
/// distinct patches and a repeated one costs nothing.
pub(super) struct Held {
    bits: [u64; 4],
}

/// Holds the patches of `rows`' ceasing tokens for `batch`, or `None` when the
/// batch ceases nothing with a patch. Cold and out of line, so the batches that
/// never need it stay as they were.
#[cold]
#[inline(never)]
pub(super) fn hold<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    rows: &[Event],
    batch: u16,
) -> Result<Option<Held>, ActError> {
    let held = Held::take(g, rows);
    if held.is_empty() {
        return Ok(None);
    }
    super::take_batch(g, batch)?;
    held.emit::<J, L, G>((g, d, log), batch, false)?;
    Ok(Some(held))
}

impl Held {
    /// The empty set.
    const fn none() -> Self {
        Self { bits: [0; 4] }
    }

    /// The patch of every `ZoneMove` of cause `Cease` in `rows` whose object
    /// is a token or copy with one, and of every move of a merged permanent,
    /// read before the batch's rows fold. Nothing for a batch with no such row
    /// (one scan of `rows`).
    fn take<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event]) -> Self {
        let mut held = Self::none();
        for ev in rows {
            if ev.kind != K::ZoneMove as u8 || ev.cause == Cause::Create as u8 {
                continue;
            }
            let slots = g.regions().slots;
            let Some(s) =
                resolve(slots, ObjRef::from_u32(ev.a)).and_then(|i| slots.get(usize::from(i)))
            else {
                continue;
            };
            // CR 731.3: a merged permanent gives back its patch wherever it goes.
            let ceases = ev.cause == Cause::Cease as u8 && s.status & status::CARRIED != 0;
            let id = if ceases || s.pile != 0 {
                copy_val::patch(s.base)
            } else {
                0
            };
            if id != 0
                && let Some(w) = held.bits.get_mut(usize::from(id >> 6))
            {
                *w |= 1 << (id & 63);
            }
        }
        held
    }

    /// Whether patch `id` is in the set.
    fn has(&self, id: u8) -> bool {
        self.bits
            .get(usize::from(id >> 6))
            .is_some_and(|w| w >> (id & 63) & 1 != 0)
    }

    /// Whether the batch ceases nothing with a patch.
    fn is_empty(&self) -> bool {
        self.bits.iter().all(|&w| w == 0)
    }

    /// Takes (`release` false) or gives back (`release` true) one reference
    /// on each patch.
    #[cold]
    #[inline(never)]
    pub(super) fn emit<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        &self,
        (g, d, log): (&mut G, &mut G::Derived, &mut L),
        batch: u16,
        release: bool,
    ) -> Result<(), ActError> {
        for id in (1..=u8::MAX).filter(|&id| self.has(id)) {
            let ev = Event::new(K::PatchRef, batch)
                .with_c(u32::from(id))
                .with_cause(u8::from(release));
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
        Ok(())
    }
}
