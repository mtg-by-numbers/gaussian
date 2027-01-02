//! `LinkSet` and `LinkClear` (CR 607.1, 607.2a): the linked-ability pool
//! (05). `LinkSet` writes the record of (`a` the owner, `b` low half the link
//! id, `b` high half the value): an existing record of the same owner and
//! link takes the new value, else the lowest free row is allocated; with no
//! free row, the lowest dead row no reader can reach is reclaimed (#1994).
//! `LinkClear` frees row `c` and zeroes it, so no dead record reaches the
//! blob. The prior record and free word are journalled before any write.

use super::*;
use crate::store::d05_cast_resolve::LinkedAbilityRecord as Rec;

const SIZE: usize = 8;

/// `LinkSet` cause bit 0: key the row by `(owner, link, value)` rather than
/// `(owner, link)`, so two owners of one link id (such as two delayed records
/// holding the same live object, CR 603.7c) keep distinct rows.
pub const LINK_BY_VALUE: u8 = 1;

/// `LinkSet` cause bit 7: always a row of its own, though another says the same. Two secret answers of one
/// player may be equal ([`secret`]). Bits 1 to 3 hold a seat (`gx_core::replace::rider`).
pub const LINK_APPEND: u8 = 1 << 7;

/// Lowest link id reserved for engine marks (`gx_core::marks::link`'s
/// `ENGINE` range: chosen type/colour, unearth, echo, exert, ring level, and
/// the once-each-turn key at `>= 0x8000`). A per-turn mark (`PER_TURN`, below
/// this floor) is freed by the turn sweep, never here.
const ENGINE_MARK_MIN: u16 = 0x7F00;

/// Highest CR 607 card-ability link id (`gx_core::marks::link::CARD`). Such a
/// link may outlive its owner: a hideaway source's record (owner the source,
/// value the exiled card's tag) is read by an ability of that source still on
/// the stack after it left (CR 607.2a, 610.3). So a card link is reclaimed
/// only once its owner is dead and its tag names no card in exile either.
const CARD_LINK_MAX: u16 = 0x00FF;

/// `gx_core::marks::link::PAID_OBJECT`: which object paid for a spell or ability.
/// It only widens a choice of a source of damage (CR 609.7a), so it gives its row
/// up to any other record that finds the pool full.
pub const PAID_OBJECT_LINK: u16 = 0x7F82;

/// `gx_core::marks::link::GONE_CARD` and `GONE_LOOKS`: how a token that is gone last looked. They too
/// only widen that choice, so they give their rows up likewise. Their owner may be gone as they are
/// written: an ability can come to name the token only as it leaves (CR 603.10a).
pub const GONE_LINKS: (u16, u16) = (0x7F83, 0x7F84);

/// `gx_core::marks::link::CHOSEN_TYPE`: its owner may be gone too. A spell goes on when its controller has
/// left the game and taken it along (CR 608.2m), and another player then chooses the type it asks for
/// (CR 800.4g).
pub const CHOSEN_TYPE_LINK: u16 = 0x7F46;

/// `gx_core::marks::link::PLAY_PERMIT`: its owner may be gone. A permission to play the cards exiled with an
/// object names that object, which may have left before the ability resolved (CR 607.2a, 608.2h). A card
/// that is gone gets no such mark: the op that writes one asks first.
pub const PLAY_PERMIT_LINK: u16 = 0x7F58;

/// `gx_core::marks::link::FORETOLD`: the card in exile is a foretold one, which is revealed as the game ends or
/// its owner leaves (CR 702.143f).
pub const FORETOLD_LINK: u16 = 0x7F5B;

/// `gx_core::marks::link::DAMAGE_SUM` and the three ids after it: the damage an object was dealt or dealt this
/// turn. Its owner may be gone: an ability of a permanent that left still has it deal damage (CR 113.7a,
/// 608.2h).
pub const DAMAGE_SUM_LINKS: (u16, u16) = (0x7EA0, 0x7EA3);

/// `gx_core::marks::link::SECRET_CHOICE`: what a player secretly chose as the owner resolves (CR 101.4), a row for
/// each answer. Its owner may be gone, as [`CHOSEN_TYPE_LINK`]'s, and its row is never given up: a full pool
/// refuses the next record.
pub const SECRET_LINK: u16 = 0x7FC1;

/// The value of a [`SECRET_LINK`] row, and who may read it: the answer in bits 0 to 7, who chose it in bits 8 to 10,
/// [`PLAYER`](secret::PLAYER) in bit 11, whose answer it is in bits 12 to 14, and [`SHOWN`](secret::SHOWN) in bit 15:
/// no bit is free. The two seats differ where another player chose for one who left while asked (CR 800.4g).
pub mod secret {
    use crate::store::d01_store_identity_zones::SeatFacts;

    /// The bits of the answer.
    pub const ANSWER: u16 = 0x00FF;
    const BY: u16 = 8;
    /// The answer is a player: a bit for their seat, and no number (CR 701.38b).
    pub const PLAYER: u16 = 1 << 11;
    const SEAT: u16 = 12;
    /// The answers were revealed: every seat reads it.
    pub const SHOWN: u16 = 1 << 15;

    /// The row of the `answer` of `seat` that `by` chose, not revealed yet; `None` for one that has no room in it.
    pub const fn row(seat: u8, by: u8, answer: u32) -> Option<u16> {
        if seat < 8 && by < 8 && answer <= ANSWER as u32 {
            Some(answer as u16 | (by as u16) << BY | (seat as u16) << SEAT)
        } else {
            None
        }
    }

    /// Whose answer the row `value` holds.
    pub const fn seat(value: u16) -> u8 {
        (value >> SEAT & 7) as u8
    }

    /// Who chose the answer the row `value` holds, and so knows it.
    pub const fn by(value: u16) -> u8 {
        (value >> BY & 7) as u8
    }

    /// The row `value` with each of its two seats turned by `f`, and the seat of a [`PLAYER`] too.
    pub fn turned(value: u16, f: impl Fn(u8) -> u8) -> u16 {
        let answer = match value & ANSWER {
            a if value & PLAYER != 0 => (0..8u8)
                .filter(|s| a >> s & 1 != 0)
                .fold(0, |m, s| m | 1 << (f(s) & 7)),
            a => a,
        };
        answer
            | value & (PLAYER | SHOWN)
            | u16::from(f(by(value)) & 7) << BY
            | u16::from(f(seat(value)) & 7) << SEAT
    }

    /// The seats whose choices `reader` knows while they are hidden: its own, and that of each player it controls
    /// now (CR 724.4). When that ends, so does this.
    pub fn known(facts: &[SeatFacts], reader: u8) -> u8 {
        let own = 1u8.checked_shl(u32::from(reader)).unwrap_or(0);
        (facts.iter().take(8).enumerate())
            .filter(|(_, f)| f.ctl_by.checked_sub(1) == Some(reader))
            .fold(own, |m, (s, _)| m | 1 << s)
    }

    /// Whether the row `value` is one that who knows the choices of the seats `known` may not read.
    pub fn hidden(value: u16, known: u8) -> bool {
        value & SHOWN == 0 && known >> by(value) & 1 == 0
    }

    /// The row `value` without its answer: who has chosen, and for whom, is no secret (CR 101.4b).
    pub const fn covered(value: u16) -> u16 {
        value & !ANSWER
    }
}

/// Whether a row of `link` may be written for an owner that is gone (CR 400.7).
const fn outlives(link: u16) -> bool {
    of_gone(link)
        || link == CHOSEN_TYPE_LINK
        || link == PLAY_PERMIT_LINK
        || link == SECRET_LINK
        || link >= DAMAGE_SUM_LINKS.0 && link <= DAMAGE_SUM_LINKS.1
}

const fn of_gone(link: u16) -> bool {
    link >= GONE_LINKS.0 && link <= GONE_LINKS.1
}

/// The tag of an object word: the slot in bits 0 to 11 and the low four bits of the incarnation above
/// (`gx_core::marks::link::tag`).
pub const fn tag(raw: u32) -> u16 {
    let o = ObjRef::from_u32(raw);
    o.slot & 0x0FFF | o.incarnation << 12
}

fn to_bytes(r: &Rec) -> [u8; SIZE] {
    let mut b = [0u8; SIZE];
    b[0..4].copy_from_slice(&r.owner.to_le_bytes());
    b[4..6].copy_from_slice(&r.link.to_le_bytes());
    b[6..8].copy_from_slice(&r.value.to_le_bytes());
    b
}

fn from_bytes(p: &[u8]) -> Option<Rec> {
    let b: &[u8; SIZE] = p.try_into().ok()?;
    Some(Rec {
        owner: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        link: u16::from_le_bytes([b[4], b[5]]),
        value: u16::from_le_bytes([b[6], b[7]]),
    })
}

fn used(free: &[u32], i: usize) -> bool {
    free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
}

impl<B: ?Sized> Regions<'_, B> {
    /// Whether `r` is a row of [`GONE_LINKS`] whose token no [`PAID_OBJECT_LINK`] row names. With no
    /// free row in the pool, any other record may take it.
    pub fn gone_unpaid(&self, r: &Rec) -> bool {
        let mut all = self.links.iter();
        of_gone(r.link) && !all.any(|p| p.link == PAID_OBJECT_LINK && p.value == tag(r.owner))
    }
}

impl<B: MarkOps> Regions<'_, B> {
    /// Whether two more records fit: that many rows are free, or [`Self::reclaim`] finds them.
    pub fn link_room(&self) -> bool {
        let row = |i: &usize| zone::bit(self.links_free, *i);
        if (0..self.links.len()).filter(row).take(2).count() == 2 {
            return true;
        }
        self.link_room_reclaimed()
    }

    /// [`Self::link_room`] of a table with no two free rows.
    #[cold]
    #[inline(never)]
    fn link_room_reclaimed(&self) -> bool {
        let gives = |(i, r): &(usize, &Rec)| {
            zone::bit(self.links_free, *i)
                || r.link == PAID_OBJECT_LINK
                || self.gone_unpaid(r)
                || self.dead_mark(r)
        };
        self.links.iter().enumerate().filter(gives).take(2).count() == 2
    }

    fn save_link(&mut self, row: usize, batch: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let prior = self
            .links
            .get(row)
            .map(to_bytes)
            .ok_or(EmitError::BadOperand(K::LinkSet))?;
        self.save::<{ region::POOLS }>(pool::LINKS, SIZE * row, &prior, batch)
    }

    fn save_link_free(&mut self, row: usize, batch: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let w = self.links_free.get(row / 32).copied().unwrap_or(0);
        self.save::<{ region::POOLS }>(pool::LINKS_FREE, 4 * (row / 32), &w.to_le_bytes(), batch)
    }

    /// Cold: the row a record takes when `links_free` has no free row: a
    /// [`PAID_OBJECT_LINK`] row with a dead owner, else one of [`GONE_LINKS`] whose token no such row
    /// names, else a [`PAID_OBJECT_LINK`] row with a live one, first one that names a token of
    /// [`GONE_LINKS`], else [`Self::reclaim_dead_mark`]'s. So
    /// those rows take no room from any other record, and what a token looked like is never forgotten
    /// before the row that names it by its tag: a later token that the tag fits would be taken for it
    /// (CR 400.7, 609.7a).
    #[cold]
    #[inline(never)]
    fn reclaim(&self) -> Option<usize> {
        let paid = |dead: bool| {
            self.links
                .iter()
                .position(|r| r.link == PAID_OBJECT_LINK && !(dead && self.live(r.owner).is_ok()))
        };
        paid(true)
            .or_else(|| self.links.iter().position(|r| self.gone_unpaid(r)))
            .or_else(|| {
                self.links.iter().position(|p| {
                    p.link == PAID_OBJECT_LINK
                        && (self.links.iter()).any(|r| of_gone(r.link) && tag(r.owner) == p.value)
                })
            })
            .or_else(|| paid(false))
            .or_else(|| self.reclaim_dead_mark())
    }

    /// Cold fallback of [`Self::reclaim`]: reclaims the lowest
    /// row whose owner `ObjRef` no longer resolves (CR 400.7) and that no
    /// reader can reach again: an engine mark (`link >= ENGINE_MARK_MIN`), or
    /// a CR 607 card-ability link (`link <= CARD_LINK_MAX`) whose tag names no
    /// card in exile ([`CARD_LINK_MAX`]). Reached only when the pool is full,
    /// so a game that never fills it plays the same.
    #[cold]
    #[inline(never)]
    fn reclaim_dead_mark(&self) -> Option<usize> {
        (0..self.links.len()).find(|&i| self.links.get(i).is_some_and(|r| self.dead_mark(r)))
    }

    /// Whether `r` is a row that [`Self::reclaim_dead_mark`] may take.
    fn dead_mark(&self, r: &Rec) -> bool {
        self.live(r.owner).is_err()
            && r.link != SECRET_LINK
            && (r.link >= ENGINE_MARK_MIN
                || (r.link <= CARD_LINK_MAX && !self.tag_in_exile(r.value)))
    }

    /// Whether link tag `value` (the slot in bits 0 to 11, the low four
    /// incarnation bits above; `gx_core::trigger::link::tag`) names an object
    /// in exile now, as the readers match it (CR 400.7).
    fn tag_in_exile(&self, value: u16) -> bool {
        let exile = crate::zone::exile(self.n);
        self.slots
            .get(usize::from(value & 0x0FFF))
            .is_some_and(|s| s.zone == exile && s.incarnation & 0x000F == value >> 12)
    }

    /// The first row at or after `base` whose bit is in `live` and which is `same`.
    #[inline(always)]
    fn link_in_word(
        &self,
        base: usize,
        mut live: u32,
        same: impl Fn(&Rec) -> bool,
    ) -> Option<usize> {
        while live != 0 {
            let i = base + live.trailing_zeros() as usize;
            live &= live - 1;
            if self.links.get(i).is_some_and(&same) {
                return Some(i);
            }
        }
        None
    }

    /// `LinkSet` and `LinkClear`.
    pub(super) fn fold_link(
        &mut self,
        kind: K,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        if kind == K::LinkSet {
            self.fold_link_set(ev)
        } else {
            self.fold_link_clear(ev)
        }
    }

    /// `LinkSet`: the owner must be live (CR 400.7), but for [`GONE_LINKS`],
    /// [`CHOSEN_TYPE_LINK`], [`PLAY_PERMIT_LINK`], [`DAMAGE_SUM_LINKS`] and [`SECRET_LINK`].
    fn fold_link_set(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let (link, value) = ((ev.b & 0xFFFF) as u16, (ev.b >> 16) as u16);
        let si = match self.live(ev.a) {
            Err(_) if outlives(link) => usize::from(ObjRef::from_u32(ev.a).slot),
            live => live?,
        };
        let by_val = ev.cause & LINK_BY_VALUE != 0;
        let searched = if ev.cause & LINK_APPEND != 0 { 0 } else { !0 };
        let len = self.links.len();
        let words = len.div_ceil(32).min(self.links_free.len());
        let (mut found, mut first_free) = (None, None);
        for (w_idx, &word) in self.links_free.iter().take(words).enumerate() {
            let base = w_idx * 32;
            if first_free.is_none() && word != 0 {
                let i = base + word.trailing_zeros() as usize;
                if i < len {
                    first_free = Some(i);
                }
            }
            let same = |r: &Rec| r.owner == ev.a && r.link == link && (!by_val || r.value == value);
            found = self.link_in_word(base, !word & searched, same);
            if found.is_some() {
                break;
            }
        }
        let full = EmitError::Capacity(CapacityExceeded {
            what: Capacity::Links,
            need: 1,
            free: 0,
        });
        let (row, fresh) = match found {
            Some(i) => (i, false),
            None => match first_free {
                Some(i) => (i, true),
                None => (self.reclaim().ok_or(full)?, false),
            },
        };
        self.save_link(row, ev.batch)?;
        if fresh {
            self.save_link_free(row, ev.batch)?;
            if let Some(w) = self.links_free.get_mut(row / 32) {
                *w &= !(1 << (row % 32));
            }
        }
        if let Some(r) = self.links.get_mut(row) {
            *r = Rec {
                owner: ev.a,
                link,
                value,
            };
        }
        Ok((ObjRef::NONE, touched(si as u16)))
    }

    /// `LinkClear`: row `c` must be in use.
    fn fold_link_clear(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let row = ev.c() as usize;
        let Some(owner) = self.links.get(row).map(|r| r.owner) else {
            return Err(EmitError::BadOperand(K::LinkClear));
        };
        if !used(self.links_free, row) {
            return Err(EmitError::BadOperand(K::LinkClear));
        }
        self.save_link(row, ev.batch)?;
        self.save_link_free(row, ev.batch)?;
        if let Some(w) = self.links_free.get_mut(row / 32) {
            *w |= 1 << (row % 32);
        }
        if let Some(r) = self.links.get_mut(row) {
            *r = Rec::ZERO;
        }
        Ok((ObjRef::NONE, touched(ObjRef::from_u32(owner).slot)))
    }
}

/// A fold that wrote the linked-ability pool, dirtying the owner's slot.
fn touched(slot: u16) -> Touched {
    Touched {
        slot: Some(slot),
        ..Touched::default()
    }
}

/// Rollback of a `LINKS` or `LINKS_FREE` record.
pub(super) fn restore<B>(
    r: &mut Regions<'_, B>,
    d: &mut DerivedRegions<'_>,
    facets: &mut FacetSet,
    target: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if target == pool::LINKS {
        let row = off / SIZE;
        match (r.links.get_mut(row), from_bytes(p)) {
            (Some(x), Some(v)) if off.is_multiple_of(SIZE) => {
                d.set_dirty_slot(ObjRef::from_u32(x.owner).slot as usize, facet::LINK);
                *x = v;
                d.set_dirty_slot(ObjRef::from_u32(v.owner).slot as usize, facet::LINK);
            }
            _ => return false,
        }
    } else {
        match (r.links_free.get_mut(off / 4), <[u8; 4]>::try_from(p)) {
            (Some(w), Ok(v)) if off.is_multiple_of(4) => *w = u32::from_le_bytes(v),
            _ => return false,
        }
    }
    *facets |= facet::LINK;
    true
}
