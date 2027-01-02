//! `gx-core::exec` `LINKED_SET` (CR 607.1, 607.2a): the cards one source
//! object's ability exiled, into set register `a`.
//!
//! One pass over the used rows of the linked-ability pool with `link == b`
//! collects each row whose exiled card is still in exile and whose link
//! belongs to the resolving ability's source (CR 607.2a: only cards that
//! ability exiled, while they stay in exile). A row that nothing can read any
//! more ([`is_over`]) is freed where the state-based actions are checked
//! (`gx-core::control::links`), so a long game does not fill the pool and no
//! later object is taken for the exiler. No allocation.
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

use gx_prog::chosen::{Question, given};
use gx_prog::op::{Ctx, Opcode};
use gx_state::event::emit::LINK_APPEND;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot as StoreSlot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::zone;
use gx_view::ce::linked::{
    Asker, COPIED, cards, is_tie, old_tag_fits, origin_now, origin_of, owner_in_place,
    tagged_in_place,
};
use gx_view::chars::chosen::Choices;
use gx_view::chars::pairs::Cells;
use gx_view::derive::{Buffer, Source};

use super::super::obj_ops::live_existing;
use super::super::{Exec, ExecError};
use super::At;

/// Words of the member bitmap: one bit per slot, and a tag's slot field is
/// 12 bits wide ([`crate::trigger::link::tag`]).
const MEMBER_WORDS: usize = 4096 / 64;
/// Whether nothing can read the link `rec` any more, `named` telling whether something that
/// waits names an object of a tag: the card has left exile, or the token or the chosen object the battlefield (CR 400.7), or the object that exiled, created or chose it is
/// gone and nothing waits that still asks for the cards exiled with it (CR 113.7a, 607.2a).
pub(crate) fn is_over(
    cells: Cells<'_>,
    rec: &LinkedAbilityRecord,
    named: impl Fn(u16) -> bool,
) -> bool {
    let live = |slot: u16, low: u16| {
        let s = cells.0.get(usize::from(slot));
        s.is_some_and(|s| s.zone != zone::NONE && (s.incarnation & 0x000F == low || old_tag_fits()))
    };
    // The tag of the exiler, and whether it is still that object.
    let (by, here) = if owner_in_place(cells, rec).is_some() {
        (rec.value, live(rec.value & 0x0FFF, rec.value >> 12))
    } else if tagged_in_place(cells, rec).is_some() {
        let o = ObjRef::from_u32(rec.owner);
        let here = gx_state::store::resolve(cells.0, o).is_some();
        (crate::trigger::link::tag(rec.owner), here)
    } else {
        return true;
    };
    !here && !named(by)
}

/// Whether the row `rec` of [`LINK_ORIGIN`] or [`MADE_UNLINKED`] tells nothing any more (CR 400.7, 607.5): its owner is
/// neither on the stack nor what a link still names: a card in exile or a token.
pub(crate) fn origin_is_over(cells: Cells<'_>, rec: &LinkedAbilityRecord) -> bool {
    let (slots, links, free, n) = cells;
    let o = ObjRef::from_u32(rec.owner);
    let at = gx_state::store::resolve(slots, o).and_then(|si| slots.get(usize::from(si)));
    let of_it = |l: &LinkedAbilityRecord| {
        let card = owner_in_place(cells, l).or_else(|| tagged_in_place(cells, l));
        is_tie(l.link) && card == Some(o)
    };
    !at.is_some_and(|s| {
        s.zone == zone::stack(n)
            || (crate::marks::used_rows(free, links.len())).any(|i| links.get(i).is_some_and(of_it))
    })
}

/// Which of its source's abilities the one on the stack as `q` is ([`origin_of`]); for `q` 0 or the source
/// itself, those `source` has now ([`origin_now`]).
pub(crate) fn origin(from: Choices<'_>, (q, source): (u32, u32)) -> u32 {
    if q == 0 || q == source {
        return origin_now(&from, source);
    }
    origin_of((from.slots, from.links, from.links_free, 0), q)
}

/// The row `id` that says the object `obj` comes from `origin`, if one does (`Exec::stage_origin`).
pub(crate) fn origin_mark(obj: u32, (id, origin): (u16, u32)) -> Option<Event> {
    use crate::marks::link::{LINK_ORIGIN, MADE_UNLINKED};
    let copied = origin & COPIED != 0;
    if origin == 0 || copied && id != LINK_ORIGIN {
        return None;
    }
    let id = if copied { MADE_UNLINKED } else { id };
    let ev = Event::new(K::LinkSet, 0);
    Some(ev.with_a(obj).with_b(u32::from(id) | origin << 16))
}

/// Whether the ability `by`, or one linked to it, exiled the card in `slot`, its source still there or
/// gone (CR 607.2a, 400.7): a member of what its `LINKED_SET` finds.
pub(crate) fn exiled_by(cells: Cells<'_>, by: Asker, slot: u16) -> bool {
    cards(cells, by).any(|o| o.slot == slot)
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
    /// The card the resolving ability is of, when its source has it from another (CR 607.5;
    /// `crate::marks::origin`).
    pub(in crate::exec) fn origin<G: EmitStore + ?Sized>(&self, g: &mut G) -> u32 {
        let source = self.ctx.slots.get(Ctx::Source as usize);
        let r = g.regions();
        origin(
            crate::chosen::choices(&r),
            (self.stack_obj, source.copied().unwrap_or(0)),
        )
    }

    /// `DESIGNATE obj, DESIGNATE_KEEP_CHOICE | kind << 8, v` (CR 607.2d): the permanent `obj` keeps `v` as
    /// what it chose, in the row an entering permanent's choice has, so the last one stands. One that has
    /// left the battlefield keeps nothing (CR 400.7).
    ///
    /// An ability that a later copy effect gave keeps it for the abilities of that effect alone, in a row of its
    /// own ([`given`]; CR 607.5). The rows of ended effects go then.
    pub(in crate::exec) fn keep_choice<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        (kind, v): (u8, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = Opcode::Designate;
        let bad = ExecError::Operand { pc, op };
        let row = gx_prog::chosen::row(kind).ok_or(bad)?;
        let v = match row.ask {
            // Nothing was chosen (CR 609.3).
            Question::Object if v == 0 => return Ok(()),
            Question::Object => crate::trigger::link::tag(v),
            _ => u16::try_from(v).map_err(|_| bad)?,
        };
        let Some(si) = live_existing(g, obj) else {
            return Ok(());
        };
        let r = g.regions();
        if r.slots
            .get(si)
            .is_none_or(|s| s.zone != zone::battlefield(r.n))
        {
            return Ok(());
        }
        let of = self.origin(g);
        // Engine point (CR 607.5): wrong, a copied ability's choice is the permanent's own.
        if of & COPIED != 0 && !gx_state::mutant::on("given-choice-is-its-own") {
            let row = given::pack(kind, v, of as u16).ok_or(ExecError::Unsupported(op))?;
            return self.keep_given(g, obj, row, pc);
        }
        // Engine point (CR 607.2d): wrong, the first choice stands.
        if gx_state::mutant::on("kept-choice-first-stands")
            && crate::chosen::choices(&g.regions())
                .linked(obj, gx_prog::chosen::one(kind))
                .get(kind)
                .is_some()
        {
            return Ok(());
        }
        let b = u32::from(row.link) | u32::from(v) << 16;
        self.stage(Event::new(K::LinkSet, 0).with_a(obj).with_b(b), pc)
    }

    /// Stages the row `new` of [`given`] on `obj`, in place of the one of the same kind and effect and of those
    /// whose effect has ended (CR 607.2d, 607.5).
    fn keep_given<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        new: u16,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (kind, _, by) = given::read(new);
        for i in 0..g.regions().links.len() {
            let r = g.regions();
            let old = r.links.get(i).is_some_and(|l| {
                let (k, _, n) = given::read(l.value);
                l.owner == obj
                    && l.link == given::LINK
                    && (k == kind && n == by || !crate::exec::effect::copied::lasts(&r, n))
            });
            if old && !crate::exec::effect::free(r.links_free, i) {
                self.stage(Event::new(K::LinkClear, 0).with_c(i as u32), pc)?;
            }
        }
        let b = u32::from(given::LINK) | u32::from(new) << 16;
        let row = Event::new(K::LinkSet, 0).with_a(obj).with_b(b);
        self.stage(row.with_cause(LINK_APPEND), pc)
    }

    /// Stages the row `id` that says the live object `obj` comes from `origin`; nothing for 0. A copied pair
    /// has a row of its own ([`COPIED`]), which only a card exiled takes.
    pub(in crate::exec) fn stage_origin(
        &mut self,
        obj: u32,
        (id, origin): (u16, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        match origin_mark(obj, (id, origin)) {
            Some(ev) => self.stage(ev, pc),
            None => Ok(()),
        }
    }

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
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let mut members = [0u64; MEMBER_WORDS];
        {
            let r = g.regions();
            let cells = crate::facts::pair_cells(&r);
            let by = Asker {
                source,
                link,
                origin: origin(crate::chosen::choices(&r), (self.stack_obj, source)),
            };
            for o in cards(cells, by) {
                // Engine point (CR 607.3): the reader takes only the first exiled card.
                if gx_state::mutant::on("linked-first-only") && members.iter().any(|w| *w != 0) {
                    continue;
                }
                let slot = usize::from(o.slot);
                if let Some(w) = members.get_mut(slot / 64) {
                    *w |= 1 << (slot % 64);
                }
            }
            every_exiled(r.slots, zone::exile(r.n), &mut members);
        }
        for (i, &w) in members.iter().enumerate() {
            let at = reg + i * 8;
            if at >= reg + t.len {
                break;
            }
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        Ok(())
    }
}
