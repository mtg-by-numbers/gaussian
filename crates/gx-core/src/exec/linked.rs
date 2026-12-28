//! `gx-core::exec` `LINKED_SET` (CR 607.1, 607.2a): the cards one source
//! object's ability exiled, into set register `a`.
//!
//! One pass over the used rows of the linked-ability pool with `link == b`
//! collects each row whose exiled card is still in exile and whose link
//! belongs to the resolving ability's source (CR 607.2a: only cards that
//! ability exiled, while they stay in exile); a row of that link whose
//! tagged object is gone is freed with a staged `LinkClear` in the same
//! batch, so a long game does not fill the pool. No allocation.
//!
//! Two row orientations are read, because the engine writes both: `LINK`
//! (CR 607.1) stores owner = the exiled card and value = the source's tag,
//! while `HIDEAWAY` (M1T-10) stores owner = the source and value = the exiled
//! card's tag. A row whose owner is the source is a `HIDEAWAY` row; one whose
//! value is the source's tag is a `LINK` row. A tag is the slot and the low
//! four incarnation bits ([`crate::trigger::link::tag`]), so a source or card
//! that left and came back is a new object and matches no old row (CR 400.7).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, Event, EventKind as K, RegionsRef};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot as StoreSlot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};
use super::At;

/// Words of the member bitmap: one bit per slot, and a tag's slot field is
/// 12 bits wide ([`crate::trigger::link::tag`]).
const MEMBER_WORDS: usize = 4096 / 64;
/// Dead rows freed per read. The walk covers every used row of the pool; only
/// the list of rows to free is bounded, and the rest are freed by a later read.
const MAX_STALE: usize = 128;

/// What one pool row is to the resolving source.
enum Row {
    /// The exiled card, still in exile.
    Member(ObjRef),
    /// The link this row records is dead: its tagged object left.
    Stale,
    /// Another source's live row under the same link.
    Other,
}

/// The card a pool row of `link` names for `source`, if it is still in exile.
fn row_of(
    slots: &[StoreSlot],
    exile: u8,
    source: u32,
    source_tag: u16,
    rec: &LinkedAbilityRecord,
) -> Row {
    let in_exile = |slot: usize, incarnation: u16| {
        slots
            .get(slot)
            .filter(|s| s.zone == exile && (s.incarnation & 0x000F) == incarnation)
            .map(|s| ObjRef {
                slot: slot as u16,
                incarnation: s.incarnation,
            })
    };
    // Whether the object a tag names is still the object it names: a slot that
    // was reused or a slot that moved on is a new object (CR 400.7).
    let tagged = |value: u16| {
        slots
            .get(usize::from(value & 0x0FFF))
            .is_some_and(|s| s.zone != zone::NONE && (s.incarnation & 0x000F) == value >> 12)
    };
    if rec.owner == source && source != 0 {
        // `HIDEAWAY`'s orientation: owner is the exiler, value the card's tag.
        let slot = usize::from(rec.value & 0x0FFF);
        return match in_exile(slot, rec.value >> 12) {
            Some(o) => Row::Member(o),
            None => Row::Stale,
        };
    }
    if source_tag != 0 && rec.value == source_tag {
        // `LINK`'s orientation: owner is the card, value the exiler's tag.
        let o = ObjRef::from_u32(rec.owner);
        return match in_exile(usize::from(o.slot), o.incarnation & 0x000F) {
            Some(s) => Row::Member(s),
            None => Row::Stale,
        };
    }
    // Another source's row under this link. The tagged object is the card in
    // `HIDEAWAY`'s orientation and the exiler in `LINK`'s; either way a tag
    // that names no object is a dead link (CR 400.7).
    if !tagged(rec.value) {
        Row::Stale
    } else {
        Row::Other
    }
}

/// Whether `source`, still there or gone, exiled the card in `slot` under `link` (CR 607.2a, 400.7): a
/// member of what its `LINKED_SET` finds.
pub(crate) fn exiled_by(r: &RegionsRef<'_>, link: u16, source: u32, slot: u16) -> bool {
    let (exile, tag) = (zone::exile(r.n), crate::trigger::link::tag(source));
    crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
        r.links.get(i).filter(|rec| rec.link == link).is_some_and(|rec| {
            matches!(row_of(r.slots, exile, source, tag, rec), Row::Member(o) if o.slot == slot)
        })
    })
}

/// The slot of the object that exiled the card in `slot` under `link`, while that object and the
/// card in exile are still the ones the row names (CR 400.7, 607.2a): the same rows as `LINKED_SET`
/// reads, asked from the card.
pub(crate) fn exiler(r: &RegionsRef<'_>, link: u16, slot: u16) -> Option<u16> {
    let exile = zone::exile(r.n);
    let live = |slot: u16| {
        r.slots.get(usize::from(slot)).map(|s| ObjRef {
            slot,
            incarnation: s.incarnation,
        })
    };
    let card = live(slot)?;
    crate::marks::used_rows(r.links_free, r.links.len()).find_map(|i| {
        let rec = r.links.get(i).filter(|rec| rec.link == link)?;
        let by = if rec.owner == card.to_u32() {
            live(rec.value & 0x0FFF)?
        } else {
            ObjRef::from_u32(rec.owner)
        };
        let here = by.slot != slot && live(by.slot) == Some(by);
        let (source, tag) = (by.to_u32(), crate::trigger::link::tag(by.to_u32()));
        let named = here.then(|| row_of(r.slots, exile, source, tag, rec))?;
        matches!(named, Row::Member(o) if o == card).then_some(by.slot)
    })
}

/// Engine point (CR 607.2a): wrong, every card in exile joins the set, not
/// only the cards this source's ability exiled. Nothing without the point.
#[inline(always)]
fn every_exiled(slots: &[StoreSlot], exile: u8, members: &mut [u64; MEMBER_WORDS]) {
    if !(gx_state::mutant::LIVE && gx_state::mutant::on("linked-set-every-exiled")) {
        return;
    }
    for (i, sl) in slots.iter().enumerate() {
        if let Some(w) = members.get_mut(i / 64).filter(|_| sl.zone == exile) {
            *w |= 1 << (i % 64);
        }
    }
}

impl Exec<'_> {
    /// `LINKED_SET a, b`: register `a` = the cards the resolving ability's
    /// source exiled under link `b` that are still in exile (CR 607.2a).
    pub(super) fn linked_set_step<J, L, G>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        G::Derived: Buffer,
    {
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, b, _] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let link = Self::imm(b);
        if link > 0x00FF {
            return Err(bad);
        }
        // One batch of its own (`MOVE_SET` after it flushes this one).
        self.need_flush(pc)?;
        let source = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        let source_tag = crate::trigger::link::tag(source);
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let mut members = [0u64; MEMBER_WORDS];
        let mut stale = [0u16; MAX_STALE];
        let mut stale_n = 0usize;
        {
            let r = g.regions();
            let exile = zone::exile(r.n);
            for i in crate::marks::used_rows(r.links_free, r.links.len()) {
                let Some(rec) = r.links.get(i) else {
                    continue;
                };
                if rec.link != link {
                    continue;
                }
                match row_of(r.slots, exile, source, source_tag, rec) {
                    // Engine point (CR 607.3): the reader takes only the
                    // first exiled card.
                    Row::Member(_)
                        if gx_state::mutant::on("linked-first-only")
                            && members.iter().any(|w| *w != 0) => {}
                    Row::Member(o) => {
                        let slot = usize::from(o.slot);
                        if let Some(w) = members.get_mut(slot / 64) {
                            *w |= 1 << (slot % 64);
                        }
                    }
                    Row::Stale => {
                        if let Some(row) = stale.get_mut(stale_n) {
                            *row = i as u16;
                            stale_n += 1;
                        }
                    }
                    Row::Other => {}
                }
            }
            every_exiled(r.slots, exile, &mut members);
        }
        for (i, &w) in members.iter().enumerate() {
            let at = reg + i * 8;
            if at >= reg + t.len {
                break;
            }
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        for &row in stale.iter().take(stale_n) {
            self.stage(Event::new(K::LinkClear, 0).with_c(u32::from(row)), pc)?;
        }
        Ok(())
    }
}
