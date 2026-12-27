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
use crate::store::d10_combat::{BlockPair, Combatant};

/// Most attached objects one departure keeps: two `ATTACHED` entries
/// (`lki_spill_kind::ATTACHED`, three object words each). A host with more
/// is kept cut short ([`CUT`]); only a reader of the record stalls.
pub const MAX_ATTACHED: usize = 6;
/// Most blocked attackers one departure keeps (same cap as [`MAX_ATTACHED`]).
pub const MAX_BLOCKING: usize = MAX_ATTACHED;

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
    read_words(l, spill, lki_spill_kind::ATTACHED)
}

pub(super) fn read_words(
    l: &Lki,
    spill: &[LkiSpill],
    kind: u8,
) -> ([u32; MAX_ATTACHED], usize, bool) {
    let mut cut = false;
    let mut out = [0u32; MAX_ATTACHED];
    let mut n = 0usize;
    let (mut at, mut steps) = (chain_head(l), 0usize);
    while let Some(e) = spill.get(usize::from(at)).filter(|_| steps <= spill.len()) {
        if e.kind == kind {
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
        self.take_obj_entries(
            s,
            head,
            lki_spill_kind::ATTACHED,
            words.get(..total).unwrap_or(&[]),
            cut,
        )
    }

    /// Chains `kind` entries holding `kept` (3 `ObjRef` words each) after `head`.
    pub(super) fn take_obj_entries(
        &mut self,
        s: &mut Spills,
        head: u16,
        kind: u8,
        kept: &[u32],
        cut: bool,
    ) -> u16 {
        let (mut first, mut prev, mut steps) = (head, head, 0usize);
        while let Some(e) = self
            .lki_spill
            .get(usize::from(prev))
            .filter(|e| prev != END && e.next != END && steps < self.lki_spill.len())
        {
            prev = e.next;
            steps += 1;
        }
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
                    kind,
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

    /// Plans `BLOCKING` spill entries for departing blocker `obj` (CR 509.1h, 608.2h).
    #[inline]
    pub(in crate::event::emit) fn spills_blocking(&mut self, s: &mut Spills, obj: u32) {
        let blk = crate::store::resolve(self.slots, ObjRef::from_u32(obj))
            .and_then(|i| self.slots.get(usize::from(i)))
            .is_some_and(|x| x.stack_source == 0 && x.status & zone::status::BLOCKING != 0);
        if blk {
            let n = self.blocking_of(obj).1;
            if n != 0 {
                (s.blocker, s.nblk) = (obj, n.min(MAX_BLOCKING + 1) as u8);
            }
        }
    }

    fn blocking_of(&self, obj: u32) -> ([u32; MAX_BLOCKING], usize) {
        let (mut out, mut n) = ([0u32; MAX_BLOCKING], 0usize);
        let (rs, ps) = live_combat(self.combat, self.combatants, self.block_pairs);
        let Some(brow) = rs
            .iter()
            .position(|c| c.obj == obj && c.flags & combat_role::MASK == combat_role::BLOCKER)
        else {
            return (out, 0);
        };
        let is_a =
            |a: &&Combatant| a.obj != 0 && a.flags & combat_role::MASK == combat_role::ATTACKER;
        for a in ps
            .iter()
            .filter(|p| usize::from(p.blocker) == brow)
            .filter_map(|p| rs.get(usize::from(p.attacker)).filter(is_a))
        {
            if let Some(dst) = out.get_mut(n) {
                *dst = a.obj;
            }
            n += 1;
            if n > MAX_BLOCKING {
                break;
            }
        }
        (out, n)
    }

    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn lki_spill_take_blocking(
        &mut self,
        s: &mut Spills,
        h: u16,
    ) -> u16 {
        let ((words, n), cut) = (self.blocking_of(s.blocker), s.nblk > MAX_BLOCKING as u8);
        s.nblk = 0;
        let kept = words.get(..n.min(MAX_BLOCKING)).unwrap_or(&[]);
        self.take_obj_entries(s, h, lki_spill_kind::BLOCKING, kept, cut)
    }
}

/// Attackers the departed blocker of LKI row `l` was blocking as it left (CR 509.1h, 608.2h).
pub fn lki_row_blocking(l: &Lki, spill: &[LkiSpill]) -> ([u32; MAX_BLOCKING], usize, bool) {
    read_words(l, spill, lki_spill_kind::BLOCKING)
}

/// Rewrites with `f` each object word the `ATTACHED` and `BLOCKING` entries of row `l`
/// hold, in place: the canonical form renumbers object references (`gx-blob`).
pub fn lki_row_objects_retarget(l: &Lki, spill: &mut [LkiSpill], f: impl Fn(u32) -> u32) {
    let (mut at, mut steps, len) = (chain_head(l), 0usize, spill.len());
    while let Some(e) = spill.get_mut(usize::from(at)).filter(|_| steps <= len) {
        if matches!(e.kind, lki_spill_kind::ATTACHED | lki_spill_kind::BLOCKING) {
            let n = usize::from(e.count & !CUT);
            for pair in e.items.as_chunks_mut::<2>().0.iter_mut().take(n) {
                let v = f(u32::from(pair[0]) | u32::from(pair[1]) << 16);
                *pair = [v as u16, (v >> 16) as u16];
            }
        }
        at = e.next;
        steps += 1;
    }
}

pub(super) fn live_combat<'a>(
    c: &[u8],
    cs: &'a [Combatant],
    ps: &'a [BlockPair],
) -> (&'a [Combatant], &'a [BlockPair]) {
    let u = |at, cap: usize| {
        c.get(at..at + 2)
            .and_then(|s| s.try_into().ok())
            .map_or(0, |b| usize::from(u16::from_le_bytes(b)))
            .min(cap)
    };
    (
        cs.get(..u(combat_at::N_COMBATANTS, cs.len()))
            .unwrap_or(&[]),
        ps.get(..u(combat_at::N_PAIRS, ps.len())).unwrap_or(&[]),
    )
}

/// Whether live attacking `atk` is blocked (`None`: any blocker; `Some(blk)`: `blk`; CR 509.1h).
pub fn combat_blocked_by(
    c: &[u8],
    cs: &[Combatant],
    ps: &[BlockPair],
    atk: u32,
    blk: Option<u32>,
) -> bool {
    let (rs, ps) = live_combat(c, cs, ps);
    let a = rs.iter().position(|x| {
        atk != 0
            && x.obj == atk
            && x.flags & combat_role::MASK == combat_role::ATTACKER
            && x.flags & combat_flag::BLOCKED != 0
    });
    let (Some(a), Some(blk)) = (a, blk) else {
        return a.is_some();
    };
    let is_b = |x: &Combatant| {
        blk != 0 && x.obj == blk && x.flags & combat_role::MASK == combat_role::BLOCKER
    };
    let hit = |b| {
        ps.iter()
            .any(|p| usize::from(p.blocker) == b && usize::from(p.attacker) == a)
    };
    rs.iter().position(is_b).is_some_and(hit)
}
