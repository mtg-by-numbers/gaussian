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
/// Most blocked attackers one departed blocker keeps (same cap as [`MAX_ATTACHED`]). Of a departed
/// attacker's blockers there is no such cap: as many as the pool has entries for, and a full pool is
/// the capacity stall `Pool`.
pub const MAX_BLOCKING: usize = MAX_ATTACHED;

/// The status bits of a creature that fights: one that leaves with neither pays one test.
pub const FIGHTS: u16 = zone::status::BLOCKING | zone::status::ATTACKING;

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

/// The object words of the entries of `kind` LKI row `l` holds, in order, however many.
pub(super) fn row_objs<'a>(
    l: &Lki,
    spill: &'a [LkiSpill],
    kind: u8,
) -> impl Iterator<Item = u32> + use<'a> {
    let (mut at, mut steps) = (chain_head(l), 0usize);
    core::iter::from_fn(move || {
        let e = spill
            .get(usize::from(at))
            .filter(|_| steps <= spill.len())?;
        at = e.next;
        steps += 1;
        let n = usize::from(e.count & !CUT) * usize::from(e.kind == kind);
        Some(e.items.as_chunks::<2>().0.iter().take(n))
    })
    .flatten()
    .map(|p| u32::from(p[0]) | u32::from(p[1]) << 16)
}

/// Most object words one departure keeps in entries of `kind`.
pub(super) fn most(kind: u8) -> usize {
    match kind {
        lki_spill_kind::BLOCKED_BY => usize::MAX,
        _ => MAX_BLOCKING,
    }
}

fn read_words(l: &Lki, spill: &[LkiSpill], kind: u8) -> ([u32; MAX_ATTACHED], usize, bool) {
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

    /// Whether LKI row `row` keeps for `obj` the objects that are attached to it now.
    #[cold]
    pub(in crate::event::emit) fn keeps_its_attached(&self, row: usize, obj: u32) -> bool {
        let (now, n) = self.attached_of(obj);
        self.lki_used(row).is_some_and(|l| {
            let was = row_objs(l, self.lki_spill, lki_spill_kind::ATTACHED);
            was.eq(now.iter().take(n).copied())
        })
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
        let mut kept = words.iter().take(total).copied();
        self.take_objs(s, head, lki_spill_kind::ATTACHED, |_| kept.next(), cut)
    }

    /// Chains `kind` entries of the object words `next` gives after `head`, the last marked when the
    /// record is `cut` short; returns the chain's head.
    pub(super) fn take_objs(
        &mut self,
        s: &mut Spills,
        head: u16,
        kind: u8,
        next: impl FnMut(&Self) -> Option<u32>,
        cut: bool,
    ) -> u16 {
        let first = self.chain_words(s, head, kind, next);
        let last = self.spill_last(first);
        if cut && let Some(e) = self.lki_spill.get_mut(usize::from(last)) {
            e.count |= CUT;
        }
        first
    }

    /// Plans the entries of a creature that departs from a combat: a blocker's `BLOCKING` ones, and
    /// an attacker's `BLOCKED_BY` ones only when some ability of the game `asks` (CR 509.1h, 608.2h,
    /// 603.10a). Without one an attacker pays the one test every creature does.
    #[inline]
    pub(in crate::event::emit) fn spills_blocking(&mut self, s: &mut Spills, obj: u32, asks: bool) {
        let fights = if asks { FIGHTS } else { zone::status::BLOCKING };
        let fights = crate::store::resolve(self.slots, ObjRef::from_u32(obj))
            .and_then(|i| self.slots.get(usize::from(i)))
            .is_some_and(|x| x.stack_source == 0 && x.status & fights != 0);
        if fights && let Some((kind, fought)) = self.fought(obj) {
            let n = fought.take(most(kind)).count();
            (s.fighter, s.nblk) = (obj, n as u16);
        }
    }

    /// The creatures departing `obj` fights now, and the kind of entry that holds them: a blocker's
    /// attackers, or an attacker's blockers. `None` for a creature in no combat.
    pub(super) fn fought(&self, obj: u32) -> Option<(u8, impl Iterator<Item = u32>)> {
        let (rs, ps) = live_combat(self.combat, self.combatants, self.block_pairs);
        let role = |c: &Combatant| c.flags & combat_role::MASK;
        let (row, c) = rs.iter().enumerate().find(|(_, c)| c.obj == obj)?;
        let blocks = role(c) == combat_role::BLOCKER;
        let (kind, other) = if blocks {
            (lki_spill_kind::BLOCKING, combat_role::ATTACKER)
        } else {
            (lki_spill_kind::BLOCKED_BY, combat_role::BLOCKER)
        };
        // Engine point (wrong): nothing is kept of what blocked an attacker that left.
        if !blocks && crate::mutant::on("departed-attacker-keeps-no-blockers") {
            return None;
        }
        let fought = ps.iter().filter_map(move |p| {
            let (b, a) = (usize::from(p.blocker), usize::from(p.attacker));
            let (own, at) = if blocks { (b, a) } else { (a, b) };
            rs.get(at)
                .filter(|x| own == row && x.obj != 0 && role(x) == other)
                .map(|x| x.obj)
        });
        Some((kind, fought))
    }

    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn lki_spill_take_blocking(
        &mut self,
        s: &mut Spills,
        h: u16,
    ) -> u16 {
        let (obj, n) = (s.fighter, usize::from(s.nblk));
        s.nblk = 0;
        let Some((kind, fought)) = self.fought(obj) else {
            return h;
        };
        let cut = fought.count() > n;
        let mut at = 0..n;
        let next = |r: &Self| at.next().and_then(|i| r.fought(obj)?.1.nth(i));
        self.take_objs(s, h, kind, next, cut)
    }
}

impl<B: MarkOps> Regions<'_, B> {
    /// The stickers on `obj` now, each the card id of its sheet and its number above it, ascending: which row each
    /// has says nothing (D8).
    fn stickers_of(&self, obj: u32) -> impl Iterator<Item = u32> {
        use crate::event::emit::sticker::{operand, rows};
        let mut last = None;
        core::iter::from_fn(move || {
            last = rows(self.stickers, self.stickers_free)
                .filter(|(_, r)| r.obj == obj)
                .map(|(i, r)| Some((operand(r.sticker, r.sticker_kind), i)))
                .filter(|x| *x > last)
                .min()?;
            last.map(|x| x.0)
        })
    }

    /// Plans the `STICKERS` entries of departing object `obj` when some ability of the game `asks` (CR 123.4,
    /// 608.2h): one status bit for an object without a sticker.
    #[inline]
    pub(in crate::event::emit) fn spills_stickers(&mut self, s: &mut Spills, obj: u32, asks: bool) {
        let worn = |x: &Slot| x.status & zone::status::STICKERED != 0;
        let there = asks
            && crate::store::resolve(self.slots, ObjRef::from_u32(obj))
                .and_then(|i| self.slots.get(usize::from(i)))
                .is_some_and(worn);
        // Engine point (CR 608.2h): wrong, an object that left had no sticker.
        if there && !crate::mutant::on("departed-object-keeps-no-stickers") {
            (s.worn, s.nstickers) = (obj, self.stickers_of(obj).count() as u8);
        }
    }

    /// Whether LKI row `row` keeps the stickers that are on `obj` now, or keeps none at all.
    pub(in crate::event::emit) fn keeps_its_stickers(&self, row: usize, obj: u32) -> bool {
        self.lki_used(row).is_some_and(|l| {
            let mut was = lki_row_stickers(l, self.lki_spill).peekable();
            was.peek().is_none() || was.eq(self.stickers_of(obj))
        })
    }

    /// Takes the planned `STICKERS` entries into the chain that starts at `head`; returns its head.
    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn lki_spill_take_stickers(
        &mut self,
        s: &mut Spills,
        head: u16,
    ) -> u16 {
        let obj = s.worn;
        let mut at = 0..usize::from(s.nstickers);
        s.nstickers = 0;
        let next = |r: &Self| at.next().and_then(|i| r.stickers_of(obj).nth(i));
        self.chain_words(s, head, lki_spill_kind::STICKERS, next)
    }
}

/// The stickers the object of LKI row `l` had as it left, each the card id of its sheet and the sticker's number
/// above it (CR 123.4, 608.2h).
pub fn lki_row_stickers<'a>(l: &Lki, spill: &'a [LkiSpill]) -> impl Iterator<Item = u32> + use<'a> {
    row_objs(l, spill, lki_spill_kind::STICKERS)
}

/// Attackers the departed blocker of LKI row `l` was blocking as it left (CR 509.1h, 608.2h).
pub fn lki_row_blocking(l: &Lki, spill: &[LkiSpill]) -> ([u32; MAX_BLOCKING], usize, bool) {
    read_words(l, spill, lki_spill_kind::BLOCKING)
}

/// Blockers of the departed attacker of LKI row `l` as it left, all of them (CR 509.1g, 608.2h,
/// 603.10a).
pub fn lki_row_blocked_by<'a>(
    l: &Lki,
    spill: &'a [LkiSpill],
) -> impl Iterator<Item = u32> + use<'a> {
    row_objs(l, spill, lki_spill_kind::BLOCKED_BY)
}

/// Rewrites with `f` each object word the `ATTACHED`, `BLOCKING` and `BLOCKED_BY` entries of row `l`
/// hold, in place: the canonical form renumbers object references (`gx-blob`).
pub fn lki_row_objects_retarget(l: &Lki, spill: &mut [LkiSpill], f: impl Fn(u32) -> u32) {
    let (mut at, mut steps, len) = (chain_head(l), 0usize, spill.len());
    while let Some(e) = spill.get_mut(usize::from(at)).filter(|_| steps <= len) {
        if matches!(
            e.kind,
            lki_spill_kind::ATTACHED | lki_spill_kind::BLOCKING | lki_spill_kind::BLOCKED_BY
        ) {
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
