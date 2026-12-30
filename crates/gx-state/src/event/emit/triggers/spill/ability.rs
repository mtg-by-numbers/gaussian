//! What the image of an activated ability that left the stack has beyond a spell's (CR 608.2h, 707.10): its
//! source, its event amount and the rows it held (D17), in one [`lki_spill_kind::ABILITY`] entry chained before
//! its `SPELL` entries. The image holds those rows as the ability did, and lets them go with its own row. They
//! are rows of objects, which hold none in turn.

use super::super::lki::{lki_ref, lki_row};
use super::*;
use core::ops::Range;

use crate::event::push_ability::{ACTIVATED, LKI_MASK};

/// An activated ability as it last was on the stack, beside its [`SpellImage`].
#[derive(Clone, Copy, Debug)]
pub struct AbilityImage {
    /// Its source, an `ObjRef` word.
    pub source: u32,
    /// Its event amount (`counters_1`).
    pub amount: u32,
    /// Its `pile` word: the row of the object its cost named, or of its source's host.
    pub paid: u16,
}

/// The entry of row `l` that holds what an ability has beyond a spell.
fn entry(l: &Lki, spill: &[LkiSpill]) -> Option<usize> {
    let mut at = chain_head(l);
    for _ in 0..spill.len() {
        let e = spill.get(usize::from(at))?;
        if e.kind == lki_spill_kind::ABILITY {
            return Some(usize::from(at));
        }
        at = e.next;
    }
    None
}

/// What the ability that LKI row `l` holds has beyond a spell, or none when the row holds no ability.
pub fn lki_row_ability(l: &Lki, spill: &[LkiSpill]) -> Option<AbilityImage> {
    let [a, b, c, d, paid, _] = spill.get(entry(l, spill)?)?.items;
    Some(AbilityImage {
        source: u32::from(a) | u32::from(b) << 16,
        amount: u32::from(c) | u32::from(d) << 16,
        paid,
    })
}

/// Rewrites the source of the ability row `l` holds with `f`: the canonical form renumbers object references.
pub(super) fn retarget(l: &Lki, spill: &mut [LkiSpill], f: impl Fn(u32) -> u32) -> bool {
    let Some(e) = entry(l, spill).and_then(|at| spill.get_mut(at)) else {
        return false;
    };
    let raw = u32::from(e.items[0]) | u32::from(e.items[1]) << 16;
    if raw == 0 {
        return false;
    }
    let v = f(raw);
    (e.items[0], e.items[1]) = (v as u16, (v >> 16) as u16);
    true
}

/// Whether stack object `s` keeps an image: a spell, or an activated ability (CR 608.2h).
pub(super) fn has_image(s: &Slot) -> bool {
    s.stack_source == 0 || s.cast_flags & ACTIVATED != 0
}

/// Whether stack object `s` keeps an [`lki_spill_kind::ABILITY`] entry beside its `SPELL` entries:
/// an activated ability, or a spell holding a paid LKI row in `pile` (CR 608.2h, 707.10).
pub(super) fn has_extra(s: &Slot) -> bool {
    // Engine point (D17, CR 608.2h): wrong, a spell's held image drops its paid row early.
    s.stack_source != 0
        || (s.pile & LKI_MASK != 0 && !crate::mutant::on("spell-image-drops-paid-row"))
}

/// Whether event-group entry `t` is the image of an ability whose source is `source` and which holds no row of
/// it, or one that a new one takes the place of ([`image_renewed`]): the source was still there as the ability
/// left, and what it last was is owed (CR 113.7a, 608.2h).
#[must_use]
pub fn lki_awaits(
    slots: &[Slot],
    lki: &[Lki],
    free: &[u32],
    spill: &[LkiSpill],
    t: ObjRef,
    source: ObjRef,
) -> bool {
    if t.incarnation != 0 || source.incarnation == 0 || is_free(free, usize::from(t.slot)) {
        return false;
    }
    let Some(l) = lki
        .get(usize::from(t.slot))
        .filter(|l| chain_head(l) != END)
    else {
        return false;
    };
    lki_row_ability(l, spill).is_some_and(|a| a.source == source.to_u32())
        && lki_row_spell(l, spill).is_some_and(|i| match lki_row(i.cast_flags & LKI_MASK) {
            NO_LKI => true,
            row => (lki.get(usize::from(row))).is_some_and(|l| image_renewed(slots, l, source)),
        })
}

impl<B: MarkOps> Regions<'_, B> {
    /// The rows the image in LKI row `l` holds, or none when `l` holds no extra entry.
    /// For a spell (`a.source == 0`), `cast_flags` holds spell flags rather than an LKI row.
    #[cold]
    #[inline(never)]
    fn image_rows(&self, l: &Lki) -> Option<[u16; 2]> {
        let a = lki_row_ability(l, self.lki_spill)?;
        let img = lki_row_spell(l, self.lki_spill)?;
        let src = if a.source != 0 {
            lki_row(img.cast_flags & LKI_MASK)
        } else {
            NO_LKI
        };
        Some([lki_row(a.paid & LKI_MASK), src])
    }

    /// [`Self::image_rows`] for the release of `l`; a row without a chain has none.
    #[inline]
    pub(in crate::event::emit) fn image_rows_of(&self, l: &Lki) -> Option<[u16; 2]> {
        match chain_head(l) {
            END => None,
            _ => self.image_rows(l),
        }
    }

    /// Whether entry `at` of the targets pool is the image of an ability of `source` that names no row of it.
    fn image_awaits(&self, at: usize, source: ObjRef) -> bool {
        // Engine point (CR 113.7a, 608.2h): wrong, what the source last was is not known to the image.
        !crate::mutant::on("ability-image-forgets-a-later-source")
            && self.targets.get(at).is_some_and(|&t| {
                lki_awaits(
                    self.slots,
                    self.lki,
                    self.lki_free,
                    self.lki_spill,
                    t,
                    source,
                )
            })
    }

    /// How many images in `run` of the targets pool await the row of `source`.
    pub(in crate::event::emit) fn images_awaiting(
        &self,
        run: Range<usize>,
        source: ObjRef,
    ) -> usize {
        run.filter(|&at| self.image_awaits(at, source)).count()
    }

    /// Journals the entry of each image in `run` that is about to name the row of `source`, and adds the rows
    /// they let go of for it to `old`.
    pub(in crate::event::emit) fn image_sources_save(
        &mut self,
        run: Range<usize>,
        source: ObjRef,
        old: &mut LkiDeltas,
        ev: u16,
    ) -> Result<(), EmitError> {
        for at in run {
            if !self.image_awaits(at, source) {
                continue;
            }
            if let Some(id) = self.image_head(at)
                && let Some(e) = self.lki_spill.get(id)
            {
                old.push(lki_row(e.items[1] & LKI_MASK), 1);
                let b = entry_to_bytes(e);
                if self.mb.is_open() {
                    self.save::<{ region::LKI }>(target::LKI_SPILL, LkiSpill::SIZE * id, &b, ev)?;
                }
            }
        }
        Ok(())
    }

    /// Names row `row`, of `source`, which left after its ability did, in each image in `run` that awaits it,
    /// which holds the row from then on (CR 113.7a, 608.2h).
    pub(in crate::event::emit) fn image_sources_put(
        &mut self,
        run: Range<usize>,
        source: ObjRef,
        row: usize,
    ) {
        for at in run {
            if !self.image_awaits(at, source) {
                continue;
            }
            if let Some(e) = self
                .image_head(at)
                .and_then(|id| self.lki_spill.get_mut(id))
            {
                e.items[1] = (e.items[1] & !LKI_MASK) | lki_ref(row as u16);
            }
            if let Some(x) = self.lki.get_mut(row) {
                x.refs = x.refs.saturating_add(1);
            }
        }
    }

    /// The first `SPELL` entry of the image that entry `at` of the targets pool names: its X and its cast flags.
    fn image_head(&self, at: usize) -> Option<usize> {
        let l = self.lki.get(usize::from(self.targets.get(at)?.slot))?;
        let (ids, n) = spell_chain(l, self.lki_spill);
        ids.first().filter(|_| n != 0).map(|&id| usize::from(id))
    }

    /// Journals one more holder of each row `obj` holds, for the image about to be taken of it, and
    /// returns them for [`Self::image_rows_put`]. None for a spell that holds no paid row.
    pub(in crate::event::emit) fn image_rows_save(
        &mut self,
        obj: ObjRef,
        ev: u16,
    ) -> Result<LkiDeltas, EmitError> {
        let mut rows = LkiDeltas::EMPTY;
        let Some(si) = crate::store::resolve(self.slots, obj) else {
            return Ok(rows);
        };
        if !self.slots.get(usize::from(si)).is_some_and(has_extra) {
            return Ok(rows);
        }
        for row in self.ability_lki(usize::from(si)) {
            rows.push(row, 1);
        }
        self.lki_room(&rows, K::GroupLki)?;
        for &(row, _) in rows.slice() {
            self.lki_save(usize::from(row), false, ev)?;
        }
        Ok(rows)
    }

    /// Adds the holders [`Self::image_rows_save`] journalled.
    pub(in crate::event::emit) fn image_rows_put(&mut self, rows: &LkiDeltas) {
        // Engine point (D17, CR 608.2h): wrong, the image does not hold the rows it names.
        if crate::mutant::on("ability-image-holds-no-rows") {
            return;
        }
        for &(row, n) in rows.slice() {
            if let Some(x) = self.lki.get_mut(usize::from(row)) {
                x.refs = x.refs.saturating_add(n);
            }
        }
    }

    /// Journals all that letting go of `rows`, those an image holds, may write. Another holder may let go of
    /// the same row or patch in the same event, so each is saved whole, whatever its count is now.
    pub(in crate::event::emit) fn image_rows_free_save(
        &mut self,
        rows: [u16; 2],
        ev: u16,
    ) -> Result<(), EmitError> {
        for r in rows {
            let k = usize::from(r);
            let Some(prior) = self.lki_used(k).copied() else {
                continue;
            };
            let b = lki_to_bytes(&prior);
            self.save_row::<{ region::LKI }, _>(target::LKI, Lki::SIZE * k, &b, ev)?;
            self.free_word::<{ region::LKI }>(target::LKI_FREE, k / 32, ev)?;
            self.lki_spill_free_save(k, ev)?;
            self.patch_chain_save(patch::lki_patch(&prior.chars_copy), ev)?;
        }
        Ok(())
    }

    /// Writes the entry of ability `s` at the end of the chain that starts at `head`; returns the chain's head.
    pub(super) fn chain_ability(&mut self, s: &mut Spills, head: u16, slot: &Slot) -> u16 {
        let prev = self.spill_last(head);
        let id = self.spill_pop(s);
        let (src, n) = (slot.stack_source, slot.counters_1);
        if let Some(e) = self.lki_spill.get_mut(usize::from(id)) {
            *e = LkiSpill {
                next: END,
                kind: lki_spill_kind::ABILITY,
                count: 5,
                items: [
                    src as u16,
                    (src >> 16) as u16,
                    n as u16,
                    (n >> 16) as u16,
                    slot.pile,
                    0,
                ],
            };
        }
        if prev == END {
            return id;
        }
        if let Some(e) = self.lki_spill.get_mut(usize::from(prev)) {
            e.next = id;
        }
        head
    }
}
