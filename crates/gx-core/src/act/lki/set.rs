//! The collecting set's last-known images (CR 608.2h, 400.7j; 04 "Data"). A `MOVE_SET`
//! with cause operand bit 8 has its batch's `ZoneMove` rows imaged before they run (layers
//! and controller included), written by `SetLki`. Any other batch pays one `set_captures`
//! test. The read is [`moved_lki`], by slot, after `end_collect`.

use gx_state::event::emit::TRIG_LKI_WORDS;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;

use super::ActError;
use super::target::Packed;
use crate::replace::ReplError;

/// The most members one capture holds: each image takes one last-known row (CR 608.2h), so
/// no store holds more.
pub(super) const MAX_SET_SNAPS: usize = gx_state::store::n8::LKI_ROWS;

/// One member's staged image.
#[derive(Clone, Copy)]
pub(in crate::act) struct SetSnap {
    lki_words: [u16; TRIG_LKI_WORDS],
}

impl SetSnap {
    pub(in crate::act) const ZERO: Self = Self {
        lki_words: [0; TRIG_LKI_WORDS],
    };
}

/// The batch's member images, collected while `with_snapshots` walks its rows: `N` is
/// [`MAX_SET_SNAPS`] for a batch that asked for images, else 0.
pub(super) struct SetStage<const N: usize> {
    /// Whether this batch is the collecting set's and asked for images.
    pub(super) on: bool,
    snaps: [SetSnap; N],
    n: usize,
}

impl<const N: usize> SetStage<N> {
    pub(super) fn new() -> Self {
        Self {
            on: N != 0,
            snaps: [SetSnap::ZERO; N],
            n: 0,
        }
    }

    /// Appends the image of moving `ev`; past [`MAX_SET_SNAPS`] is a stall, never a drop.
    pub(super) fn record(&mut self, ev: &Event, p: &Packed<'_>) -> Result<(), ReplError> {
        if !self.on || !super::is_object_move(ev) {
            return Ok(());
        }
        let dst = self.snaps.get_mut(self.n).ok_or(ReplError::Staging)?;
        dst.lki_words = super::pending::pack_image(ev, p);
        self.n += 1;
        Ok(())
    }

    pub(super) fn view(&self) -> &[SetSnap] {
        self.snaps.get(..self.n).unwrap_or(&[])
    }
}

/// Emits a drop of the previous images, then entry i of n each, before the `ZoneMove` rows.
pub(super) fn emit_set_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    snaps: &[SetSnap],
    batch: u16,
) -> Result<(), ActError> {
    if snaps.is_empty() {
        return Ok(());
    }
    let fail = |err| ActError::Emit { row: 0, err };
    if g.regions().set_lki_run().is_some() {
        let ev = Event::new(K::SetLki, batch).with_cause(1);
        emit::<J, L, G>(g, d, log, &ev, &[]).map_err(fail)?;
    }
    for (i, s) in snaps.iter().enumerate() {
        let ev = Event::new(K::SetLki, batch)
            .with_b(i as u32)
            .with_c(snaps.len() as u32);
        emit::<J, L, G>(g, d, log, &ev, &s.lki_words).map_err(fail)?;
    }
    Ok(())
}

/// The image the innermost `Resolve` frame holds of the member of set register `reg` that
/// left slot `slot` (CR 608.2h, 400.7j). A row counts only when its `new_ref` is the slot's
/// present object, or, unless `only_own`, that of the first card of the permanent it was part of; a slot not in
/// the register has none.
#[cold]
#[inline(never)]
pub fn moved_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    (reg, only_own): (usize, bool),
    slot: u16,
) -> Option<Lki> {
    let r = g.regions();
    if !r.set_has(reg, usize::from(slot)) {
        return None;
    }
    let (first, count) = r.set_lki_run()?;
    let now = ObjRef {
        slot,
        incarnation: r.slots.get(usize::from(slot))?.incarnation,
    }
    .to_u32();
    let own = image_where(&r, (first, count), |new| new == now);
    // CR 713.8c, 731.3c: a card beside the first one was the same permanent.
    if own.is_some() || only_own {
        return own;
    }
    let tag = super::read::beside_first(g, usize::from(slot))?;
    image_where(&g.regions(), (first, count), |new| {
        crate::marks::link::tag(new) == tag
    })
}

/// The image in the run at `first` of `count` whose object went to a reference `is` holds for.
fn image_where<B: ?Sized>(
    r: &emit::Regions<'_, B>,
    (first, count): (usize, usize),
    is: impl Fn(u32) -> bool,
) -> Option<Lki> {
    r.targets.get(first..first + count)?.iter().find_map(|t| {
        let l = (t.incarnation == 0)
            .then(|| r.lki.get(usize::from(t.slot)).copied())
            .flatten()?;
        is(l.new_ref).then_some(l)
    })
}
