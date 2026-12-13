//! The `ATTACHED` entries of the LKI spill pool (CR 608.2h, 113.7a): the
//! objects that were attached to a departed object, kept so an ability that
//! counts what was attached to its source reads the count it last had.
//!
//! Layout: `layouts/06-lki-spill.toml`, kind [`lki_spill_kind::ATTACHED`]:
//! up to three `ObjRef` words an entry, at most two entries chained after
//! the row's others. A host with nothing attached has no chain and takes no
//! entry; one with more than [`MAX_ATTACHED`] keeps the first six and marks
//! the last entry's `count` with [`CUT`] (a record cut short).

use super::*;

/// Most attached objects one departure keeps: two `ATTACHED` entries
/// (`lki_spill_kind::ATTACHED`, three object words each). A host with more
/// is kept cut short ([`CUT`]); only a reader of the record stalls.
pub const MAX_ATTACHED: usize = 6;

/// Object words one `ATTACHED` entry holds.
const ATT_PER_ENTRY: usize = 3;

/// Bit 7 of the last `ATTACHED` entry's `count`: more were attached than the
/// entries hold, so the record is not the whole set (no new stored field).
const CUT: u8 = 0x80;

/// `ATTACHED` entries `natt` attached objects take.
pub(super) fn entries(natt: u8) -> usize {
    (natt as usize).min(MAX_ATTACHED).div_ceil(ATT_PER_ENTRY)
}

/// The objects that were attached to the departed object LKI row `l` holds
/// the record of, as `ObjRef` words, and how many (CR 608.2h): the words of
/// its `ATTACHED` entries, in the order the host's chain listed them, and
/// whether the record was cut short (more were attached than it holds).
pub fn lki_row_attached(l: &Lki, spill: &[LkiSpill]) -> ([u32; MAX_ATTACHED], usize, bool) {
    let mut cut = false;
    let mut out = [0u32; MAX_ATTACHED];
    let mut n = 0usize;
    let (mut at, mut steps) = (chain_head(l), 0usize);
    while let Some(e) = spill.get(usize::from(at)).filter(|_| steps <= spill.len()) {
        if e.kind == lki_spill_kind::ATTACHED {
            cut |= e.count & CUT != 0;
            for pair in e
                .items
                .as_chunks::<2>()
                .0
                .iter()
                .take(usize::from(e.count & !CUT))
            {
                let Some(dst) = out.get_mut(n) else {
                    return (out, n, cut);
                };
                *dst = u32::from(pair[0]) | u32::from(pair[1]) << 16;
                n += 1;
            }
        }
        at = e.next;
        steps += 1;
    }
    (out, n, cut)
}

impl<B: MarkOps> Regions<'_, B> {
    /// Records the objects attached to departing object `obj` now, for the
    /// fresh row the fold is about to hold (CR 608.2h, 113.7a): the fold runs
    /// before the departing batch's `ZoneMove`, so its chain is still whole,
    /// and a state-based action has not yet put an Aura that leaves with it
    /// away. A host with nothing attached has no chain and pays one compare;
    /// more than [`MAX_ATTACHED`] keeps the first six, cut short.
    #[inline]
    pub(in crate::event::emit) fn spills_attached(
        &mut self,
        s: &mut Spills,
        obj: u32,
    ) -> Result<(), EmitError> {
        let Some(si) = crate::store::resolve(self.slots, ObjRef::from_u32(obj))
            .map(usize::from)
            .filter(|&si| {
                self.slots
                    .get(si)
                    .is_some_and(|x| x.stack_source == 0 && x.attach_head != 0)
            })
        else {
            return Ok(());
        };
        let n = crate::event::emit::attached_to(self.slots, si).count();
        s.host = obj;
        s.natt = n.min(MAX_ATTACHED + 1) as u8;
        Ok(())
    }

    /// The objects attached to `obj`, as `ObjRef` words, and how many.
    fn attached_of(&self, obj: u32) -> ([u32; MAX_ATTACHED], usize) {
        let mut out = [0u32; MAX_ATTACHED];
        let mut n = 0usize;
        let Some(si) = crate::store::resolve(self.slots, ObjRef::from_u32(obj)) else {
            return (out, 0);
        };
        for x in crate::event::emit::attached_to(self.slots, usize::from(si)) {
            let (Some(dst), Some(o)) = (out.get_mut(n), self.slots.get(x)) else {
                break;
            };
            *dst = ObjRef {
                slot: x as u16,
                incarnation: o.incarnation,
            }
            .to_u32();
            n += 1;
        }
        (out, n)
    }

    /// Takes the fold's attached objects into `ATTACHED` entries chained after
    /// `head`; returns the chain's head. They were planned beside the others.
    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn lki_spill_take_attached(
        &mut self,
        s: &mut Spills,
        head: u16,
    ) -> u16 {
        let (words, total) = self.attached_of(s.host);
        let cut = s.natt > MAX_ATTACHED as u8;
        s.natt = 0;
        let (mut first, mut prev) = (head, head);
        let mut steps = 0usize;
        while let Some(e) = self
            .lki_spill
            .get(usize::from(prev))
            .filter(|e| prev != END && e.next != END && steps < MAX_SPILL)
        {
            prev = e.next;
            steps += 1;
        }
        let kept = words.get(..total).unwrap_or(&[]);
        for (i, chunk) in kept.chunks(ATT_PER_ENTRY).enumerate() {
            let id = self.spill_pop(s);
            let mut items = [0u16; 6];
            for (pair, w) in items.as_chunks_mut::<2>().0.iter_mut().zip(chunk) {
                *pair = [*w as u16, (*w >> 16) as u16];
            }
            let last = cut && (i + 1) * ATT_PER_ENTRY >= kept.len();
            if let Some(e) = self.lki_spill.get_mut(usize::from(id)) {
                *e = LkiSpill {
                    next: END,
                    kind: lki_spill_kind::ATTACHED,
                    count: chunk.len() as u8 | if last { CUT } else { 0 },
                    items,
                };
            }
            if prev == END {
                first = id;
            } else if let Some(e) = self.lki_spill.get_mut(usize::from(prev)) {
                e.next = id;
            }
            prev = id;
        }
        first
    }
}
