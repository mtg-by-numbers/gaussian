//! The scan of `FOR_EACH_OBJ` and `COUNT` for the first object that passes a
//! filter (the loop and query ops of [`super`]), and what it reads of a source
//! that is gone: the objects that were attached to it as it left (CR 113.7a,
//! 608.2h; `lki_spill_kind::ATTACHED`, `layouts/06-lki-spill.toml`).

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::Ctx;
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_view::ce::part::zone_bit;
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

use super::mutants::{fails, unseen};
use crate::exec::{Exec, ExecError, SEAT_LIMIT};

impl Exec<'_> {
    /// Fills `cx.meld_name` and `cx.source_name` for filter `f` (CR 701.42b, 201.2a, 201.5), and
    /// the object a register holds that `f` compares with (CR 608.2c).
    pub(crate) fn fill_names<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        d: &G::Derived,
        f: &pf::Filter,
        cx: &mut FilterCx,
    ) where
        G::Derived: Buffer,
    {
        let (v, prog) = (d.view(), self.work.derive.prog);
        crate::filter_cx::fill_names(g, &v, prog, f, cx, self.stack_obj);
        let regs = (&self.regs.r[..], self.regs.dead, self.group);
        crate::filter_cx::event_ref::fill_held(g, (&v, prog), f, cx, regs);
    }

    /// The objects attached to `source` as it left, when it is gone and `f`
    /// asks what is attached to it (CR 113.7a, 608.2h); `None` otherwise. A
    /// record cut short (more attached than it holds) is a pool capacity
    /// stall, here and nowhere before: only a reader of it stalls.
    fn held_attached<G: EmitStore + ?Sized>(
        g: &mut G,
        f: &pf::Filter,
        source: u32,
        pc: u16,
    ) -> Result<Option<([u32; gx_state::event::emit::MAX_ATTACHED], usize)>, ExecError> {
        if !f.reads_attached()
            || source < SEAT_LIMIT
            || reads_live_board()
            || gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(source)).is_some()
        {
            return Ok(None);
        }
        match crate::act::held_lki_attached(g, source) {
            Some((_, _, true)) => Err(ExecError::Emit {
                pc,
                row: 0,
                err: gx_state::event::EmitError::Capacity(gx_state::journal::CapacityExceeded {
                    what: gx_state::journal::Capacity::Pool,
                    need: 1,
                    free: 0,
                }),
            }),
            Some((w, n, false)) if n != 0 => {
                Self::check_gone(g, w.get(..n).unwrap_or(&[]), pc)?;
                Ok(Some((w, n)))
            }
            _ => Ok(None),
        }
    }

    /// How many objects that pass `f` were attached to the source as it left, when it is gone and a number was
    /// kept (CR 113.7a, 608.2h): right however many they were and whatever has become of them.
    pub(super) fn attached_then(&self, g: &mut impl EmitStore, f: &pf::Filter) -> Option<u32> {
        let source = self.ctx_of(Ctx::Source);
        if !f.counts_attached(true)
            // Mutants: the count looks at what is there now.
            || reads_live_board()
            || incarnation_only()
            || gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(source)).is_some()
        {
            return None;
        }
        let l = crate::act::lki::top_source_lki_row(g, source)?;
        f.counts_attached(self.ctx_of(Ctx::Controller) == u32::from(l.controller()))
            .then(|| crate::act::lki::kept_attached(&chars::from_bytes(&l.chars_copy)))?
    }

    /// Stops where `f` asks what a source that has left was blocking, more than its record
    /// holds (CR 608.2h).
    #[inline]
    pub(in crate::exec) fn blocked_known<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        f: &pf::Filter,
        pc: u16,
    ) -> Result<(), ExecError> {
        let source = self.ctx_of(Ctx::Source);
        crate::control::combat::blocked_known(&g.regions(), f, self.stack_obj, source)
            .map_err(|err| ExecError::Emit { pc, row: 0, err })
    }

    /// Whether the object a record names (slot and incarnation) is the one in
    /// its slot still or only changed zones since: a card keeps its slot for
    /// the game (CR 400.7), so a card there is the one named; a slot free, or
    /// held by a token or a copy of another incarnation, is an object that
    /// ceased to exist (CR 111.7, 704.5d), which no slot holds any more.
    fn still_held(slots: &[gx_state::store::d01_store_identity_zones::Slot], word: u32) -> bool {
        let o = ObjRef::from_u32(word);
        slots.get(usize::from(o.slot)).is_some_and(|s| {
            s.incarnation == o.incarnation
                || (s.zone != gx_state::zone::NONE
                    && s.status & gx_state::zone::status::CARRIED == 0)
        })
    }

    /// CR 608.2h, 113.7a: an attached object that has ceased to exist was
    /// counted by what it was, and nothing keeps its characteristics: the
    /// count stalls on the last-known record by name, never a wrong count.
    fn check_gone<G: EmitStore + ?Sized>(
        g: &mut G,
        words: &[u32],
        pc: u16,
    ) -> Result<(), ExecError> {
        let slots = g.regions().slots;
        if words.iter().all(|&w| Self::still_held(slots, w)) {
            return Ok(());
        }
        Err(ExecError::Emit {
            pc,
            row: 0,
            err: gx_state::event::EmitError::Capacity(gx_state::journal::CapacityExceeded {
                what: gx_state::journal::Capacity::Lki,
                need: 1,
                free: 0,
            }),
        })
    }

    /// What a filter of this ability reads of the ability itself and of `source`.
    #[inline]
    fn match_cx<G: EmitStore + ?Sized>(&self, g: &mut G, f: &pf::Filter, source: u32) -> FilterCx {
        FilterCx {
            controller: self.ctx_of(Ctx::Controller) as u8,
            // CR 115.1c: the seats in the game, read by a per-seat control test.
            seats: super::seats(g) as u8,
            source,
            attached: if f.reads_attached() {
                crate::act::lki::attached_for_filter(g, self.group, source)
            } else {
                0
            },
            source_card: if f.reads_source_card() {
                crate::act::lki::source_card_for_resolving(g, source)
            } else {
                0
            },
            // CR 107.3a: the X the spell or ability announced.
            x: gx_prog::filter::x_i16(self.ctx_of(Ctx::X)),
            protector: crate::chosen::protector_cx(g, f, source),
            // CR 510.2: the source's damage seats, read only for the history atom.
            mark: crate::target::mark_of(g, f, source),
            ..FilterCx::default()
        }
    }

    /// The first slot from `from` whose object passes `f` for the
    /// ability's controller, as an ObjRef. Caller pulled `ViewId::Chars`.
    pub(super) fn first_match<G: EmitStore + Source + ?Sized>(
        &self,
        g: &mut G,
        d: &G::Derived,
        f: &pf::Filter,
        from: usize,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let source = self.ctx_of(Ctx::Source);
        let mut cx = self.match_cx(g, f, source);
        self.fill_names(g, d, f, &mut cx);
        // CR 607.2, 608.2d: the choice made as it resolves, else the ability's
        // source's own, read only for an atom that asks for it.
        crate::chosen::fill_resolving(g, f, &mut cx, self.stack_obj);
        self.fill_event(g, f, &mut cx); // CR 603.2
        // CR 608.2h: the values the routine computed before this op.
        crate::filter_cx::regs::fill(&mut cx, f, &self.regs.r, self.regs.dead);
        // CR 608.2b, 115.3: the targets the resolving object holds.
        crate::filter_cx::targets::fill_resolving(g, d, f, &mut cx, self.stack_obj);
        // CR 113.7a, 608.2h: a source that is gone has the objects attached to
        // it as it left, whichever zone they are in now.
        let held = Self::held_attached(g, f, source, pc)?;
        self.blocked_known(g, f, pc)?; // CR 608.2h
        let prog = self.work.derive.prog;
        let v = d.view();
        let mut r = g.regions();
        let named = f.only_zone(zone_bit::BATTLEFIELD);
        // A slot at or past the high-water mark was never used: it is the free
        // slot (zone `NONE`), which `unseen` skips and `held` never names.
        let hi = usize::from(r.header.slot_high).min(r.slots.len());
        let with_set = f.shared_sets().next().is_some();
        for si in from..hi {
            let mut shared = 0;
            if with_set {
                shared = crate::filter_cx::shared::bit(f, g, (&v, prog), (si, &cx)); // CR 109.3
                r = g.regions();
            }
            let Some(s) = r.slots.get(si) else {
                break;
            };
            if unseen(s, cx.controller) {
                continue;
            }
            let was = held
                .as_ref()
                .and_then(|(w, n)| held_at(w.get(..*n)?, si, s));
            // CR 108.2: a waiting copy is no card, but what was attached is the object as it left.
            let e = match was {
                Some(_) => gx_view::chars::get(&v, si).map(gx_view::chars::as_on_battlefield),
                None if gx_state::zone::no_card(s, r.n) => None,
                None => gx_view::chars::get_named(&v, named, si),
            };
            let Some(e) = e else {
                continue;
            };
            let (slot, incarnation) = (si as u16, s.incarnation);
            let now = ObjRef { slot, incarnation }.to_u32();
            // CR 608.2h, 400.7: it is the object that was attached, not the one its card has become,
            // so "other than" the giver of the ability knows it (CR 201.5a). Engine point: the new one.
            let o = was
                .filter(|_| !gx_state::mutant::on("attached-as-it-left-is-the-new-object"))
                .unwrap_or(now);
            let mut c = gx_view::chars::candidate(prog, &e, o, f, Some(s));
            if was.is_some() {
                c.attached_to = source;
            }
            let st = (&*r.slots, &*r.counter_spill);
            chars::fill_counters(&mut c, f, st.1, Some(s)); // CR 122.1
            chars::fill_worn(&mut c, f, (&v, prog), st, (si, cx.controller));
            chars::fill_face(&mut c, f, ((v.chars_spill, &*r.patches), prog), Some(s), &e); // CR 702.29b, 702.51a
            crate::trigger::suspend::fill_given(&mut c, f, &r, si); // CR 702.62a
            // CR 508.1b: whom the creature attacks, from the combat table.
            if f.reads_defender() {
                c.defender = crate::control::combat::defender_code(&r, &v, si, cx.controller, f);
                c.blocked_by =
                    crate::control::combat::blocked_by_bits(&r, f, o, &cx, self.stack_obj);
                crate::facts::fill_object_facts(&mut c, &r, si);
            }
            crate::facts::fill_damage_pair(&mut c, f, &r, &cx, o);
            c.worn |= shared;
            // CR 800.4a: the resolving object itself, of a player who has left, is no object on the stack.
            if pf::test(f, &c, &cx) && !fails(f, &c, &e) && !crate::exec::obj_ops::ceased(&r, s) {
                return Ok(Some(o));
            }
        }
        Ok(None)
    }
}

/// Mutant: the count reads the live board, where the source is gone.
fn reads_live_board() -> bool {
    gx_state::mutant::on("count-attached-reads-live-board")
}

/// Mutant: a card that changed zones is taken for a new object.
fn incarnation_only() -> bool {
    gx_state::mutant::on("count-attached-incarnation-only")
}

/// The object of `held`, the ones attached to the source as it left, that was in slot `si`, now `s`.
/// The record names it by slot and incarnation; a stale one stalled in `held_attached`, so a slot
/// match is the object itself or a card that changed zones since.
#[inline]
fn held_at(
    held: &[u32],
    si: usize,
    s: &gx_state::store::d01_store_identity_zones::Slot,
) -> Option<u32> {
    held.iter().copied().find(|&x| {
        let o = ObjRef::from_u32(x);
        s.zone != gx_state::zone::NONE
            && o.slot == si as u16
            && (o.incarnation == s.incarnation || !incarnation_only())
    })
}
