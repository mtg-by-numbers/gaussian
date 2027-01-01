//! `gx-core::exec::seat_ops`: the ops whose subject is a seat's own
//! resources, `DRAW`, `ADD_MANA` and the counters family, on the seat branch
//! of `ADD_COUNTERS`/`REMOVE_COUNTERS`.
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Evaluation model" (D14); CR 121.2, 121.4, 106.4, 107.1b, 122.
//!
//! `DRAW` stages one batch per card so `iter` counts the draws it has done
//! and a restart continues from there (W4-7); from an empty library a draw
//! with no card sets the seat's flag (121.4, 704.5b). `ADD_MANA`'s `b` is a
//! mana word (gx-state `event::mana::word`) and a zero count adds nothing
//! (106.5, CR 107.5). Only a seat can hold counters directly, so an operand
//! below [`super::SEAT_LIMIT`] is the seat branch and anything above is an
//! object that must be live (400.7) to take them.
//!
//! Cost: one `val` per operand, one header read for the seat count, then the
//! same stage the dispatcher used to do here.

use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine, SEAT_LIMIT, amount, each, live_existing};

/// `ADD_COUNTERS` counter-operand flag bit (`b`): places the counters as the
/// object enters the battlefield on a staged `ZoneMove` in the current batch
/// (CR 122.6, 614.1c).
pub const ENTERING_COUNTER: u16 = 0x100;

/// `ADD_COUNTERS` counter-operand flag with id 0 (`b`): the count `n` is a
/// multiplier, and each kind of counter the object holds gets `n` times its own
/// number (CR 701.10e: `n = 1` doubles every kind). Objects only. A
/// `REMOVE_COUNTERS` with it takes `n` times each kind's number off (CR 122.1:
/// `n = 1` removes every counter of every kind).
pub const EACH_KIND_COUNTER: u16 = 0x200;

/// `ADD_COUNTERS` counter-operand flag with id 0 (`b`): `c` is an object, and the counters are
/// "its counters", as many of each kind as it has, or had as it left (CR 122.8, 608.2h). A put:
/// nothing is taken off that object.
pub const KINDS_OF_COUNTER: u16 = 0x400;

/// Whether seat `s` has left the game, so a draw, mana or counters for it do
/// nothing (CR 800.4a, 101.3). Engine point: wrong, a departed seat acts.
#[inline(always)]
fn departed<G: EmitStore + ?Sized>(g: &mut G, s: u8) -> bool {
    each::left(g, s) && !gx_state::mutant::on("departed-seat-acts")
}

impl Exec<'_> {
    /// `DRAW`: CR 121.2 draws one card at a time, each in its own batch.
    pub(super) fn draw<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let (Some(v), Some(n)) = (
            self.val(routine, ins.args[0], pc, op)?,
            self.val(routine, ins.args[1], pc, op)?,
        ) else {
            return Ok(());
        };
        let s = Self::seat(g, v, pc, op)?;
        // CR 800.4a, 101.3: a seat that left the game draws nothing: no
        // card, no `Draw` event, and no batch at all, so a departed-seat
        // `DRAW` inside an open batch is not an error either.
        if departed(g, s) {
            return Ok(());
        }
        // Wrong rule the scenario crate turns on (docs/hld/16-scenarios.md): the
        // state-based check runs here, in the middle of a resolving routine.
        if gx_state::mutant::on("state-actions-between-instructions") {
            self.sweep_dead_creatures::<J, L, G>(g, d, log, pc)?;
        }
        // A count past every slot only repeats drawing from an empty library;
        // capped so a draw loop stays inside the op budget.
        let mut count = amount(n).min(g.regions().slots.len() as u32 + 1);
        // Engine point (CR 614.7): a draw of no cards still proposes one draw,
        // so a draw replacement has an event to replace.
        if count == 0 && gx_state::mutant::on("draw-of-none-proposes-one") {
            count = 1;
        }
        if count > 0 {
            self.need_flush(pc)?;
        }
        if self.drew_otherwise(g, d, (s, count), pc)? {
            return Ok(());
        }
        // One batch per draw, so `iter` counts the draws done; a restart
        // continues from there (W4-7).
        // A restart past the last draw keeps the card that draw left (`Exec::aux`).
        self.drawn = match core::mem::take(&mut self.aux) {
            0 => None,
            o => Self::in_hand(g, s, ObjRef::from_u32(o)).filter(|_| self.iter > 0),
        };
        while u32::from(self.iter) < count {
            // Engine point (CR 121.2): a multi-card draw stops after the first
            // draw resumes from a replacement choice instead of offering each draw.
            if self.iter > 0 && gx_state::mutant::on("dredge-once-per-batch") {
                break;
            }
            let top = {
                let r = g.regions();
                let lib = (zone::library(s as usize), r.n);
                let lib = zone::cards(r.order, r.zones, r.index, r.slots, lib);
                zone::drawn(lib, 0).and_then(|slot| {
                    r.slots.get(slot as usize).map(|sl| ObjRef {
                        slot,
                        incarnation: sl.incarnation,
                    })
                })
            };
            // Engine point (CR 121.6a): wrong, a draw from an empty library is
            // not proposed, so no draw replacement applies to it.
            if gx_state::mutant::on("empty-draw-not-proposed") && top.is_none() {
                break;
            }
            self.stage(Event::draw(0, s, top.map_or(0, ObjRef::to_u32)), pc)?;
            self.flush_draw::<J, L, G>(g, d, log, (s, top), pc)?;
            if Self::game_over(g) {
                break;
            }
            if self.extra_draw(g, top) {
                count += 1;
            }
            // CR 121.6c, 614.11b: a draw a replacement touched leaves no
            // card for an additional action; an empty library has none.
            // Engine point (`gx-scenario` `mutant::rules_scn_609_616`).
            let replaced = self.result != 0 && !crate::replace::drawn::keeps_its_card();
            // The drawn card is a new object in the hand (CR 400.7): its
            // slot's incarnation now, not the one it had in the library.
            self.drawn = top
                .filter(|_| !replaced)
                .and_then(|o| {
                    g.regions()
                        .slots
                        .get(o.slot as usize)
                        .map(|sl| (o.slot, sl))
                })
                .map(|(slot, sl)| {
                    ObjRef {
                        slot,
                        incarnation: sl.incarnation,
                    }
                    .to_u32()
                });
            // CR 121.4: once an unreplaced draw finds an empty library, the
            // seat's empty-draw flag is set and repeating it would do nothing
            // more (no card drawn, no draw trigger, no draw tally); a replaced
            // one goes on (121.6a). Engine point: wrong, that ends it too.
            let ends =
                gx_state::mutant::LIVE && gx_state::mutant::on("replaced-empty-draw-ends-draws");
            if top.is_none() && (self.result == 0 || ends) {
                break;
            }
        }
        Ok(())
    }

    /// Whether something else is done in place of all the `count` cards that `s` is about to draw by this
    /// instruction (CR 121.2a, 616.1g): it is staged then, before any of them is looked at.
    #[inline(always)]
    fn drew_otherwise<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        of: (u8, u32),
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        if self.iter != 0 || self.aux != 0 {
            return Ok(false);
        }
        let Some(ev) = crate::replace::whole_draw(g, d, &mut self.work.derive, of)
            .map_err(|e| ExecError::Act { pc, err: e.into() })?
        else {
            return Ok(false);
        };
        self.drawn = None;
        // Its one batch is all of them: the restart behind it draws no more.
        self.iter = u16::MAX - 1;
        self.stage(ev, pc).map(|()| true)
    }

    /// Writes one draw of `top` by seat `s`. When it waits on a question, `aux` keeps the card for
    /// the restart: asked by a replacement the draw may still be, the card as it is in the library;
    /// asked by the drawn card itself (CR 702.94a), the draw is done. A replaced draw leaves none
    /// (CR 121.6c); one replaced by the answer takes it back (`control::resolve::draw_replaced`).
    #[inline(always)]
    fn flush_draw<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (s, top): (u8, Option<ObjRef>),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let done = self.flush::<J, L, G>(g, d, log, pc);
        if done.is_err() && (self.result == 0 || crate::replace::drawn::keeps_its_card()) {
            // Wrong rule (scenario mutant `DeclinedReplacementLosesTheCard`): only a done draw's.
            let lost = gx_state::mutant::on("declined-replacement-loses-the-drawn-card");
            self.aux = top.map_or(0, |o| {
                Self::in_hand(g, s, o).unwrap_or(if lost { 0 } else { o.to_u32() })
            });
        }
        done.map(|_| ())
    }

    /// The card `o`, named in the library or in the hand, as it is in seat `s`'s hand now; none
    /// when it is not there, or has been elsewhere since (CR 400.7).
    #[cold]
    fn in_hand<G: EmitStore + ?Sized>(g: &mut G, s: u8, o: ObjRef) -> Option<u32> {
        let sl = g.regions().slots.get(usize::from(o.slot))?;
        let same = sl.incarnation == o.incarnation
            || sl.incarnation == zone::next_incarnation(o.incarnation);
        (sl.zone == zone::hand(usize::from(s)) && same).then(|| {
            ObjRef {
                slot: o.slot,
                incarnation: sl.incarnation,
            }
            .to_u32()
        })
    }

    /// Engine point (`gx-scenario` `mutant::eng_split_one_card`, `eng_inset_frames`):
    /// a split, Omen, prepare or Adventurer card drawn counts as two draws.
    fn extra_draw<G: EmitStore + ?Sized>(&self, g: &mut G, top: Option<ObjRef>) -> bool {
        top.is_some_and(|o| {
            let card = g.regions().slots.get(o.slot as usize).map(|sl| sl.card);
            card.is_some_and(|c| {
                use gx_view::ce::part::layout;
                match self.work.derive.prog.layout(c) {
                    layout::SPLIT => gx_state::mutant::on("split-draw-counts-two"),
                    layout::OMEN => gx_state::mutant::on("omen-draw-counts-two"),
                    layout::PREPARE => gx_state::mutant::on("prepare-draw-counts-two"),
                    layout::ADVENTURE => gx_state::mutant::on("adventure-draw-counts-two"),
                    _ => false,
                }
            })
        })
    }

    /// `DRAWN`: register `a` takes the card the last `DRAW` drew, or is left
    /// dead (so an op reading it skips) when that draw was replaced, drew
    /// from an empty library or has not happened (CR 121.6c, 614.11b).
    pub(super) fn drawn_op(&mut self, ins: &Instr) {
        match (ins.args[0], self.drawn) {
            (a, Some(v)) => self.set(a, v),
            (Arg::Reg(r), None) => self.regs.dead |= 1 << r,
            _ => {}
        }
    }

    /// `ADD_MANA`: CR 106.4 adds the word `b` to the seat's pool, tagging
    /// [`mana::SNOW`] when `ctx.source` is a snow object (CR 107.4h, 205.4g).
    pub(super) fn add_mana<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let (Some(v), Some(w)) = (
            self.val(routine, ins.args[0], pc, op)?,
            self.val(routine, ins.args[1], pc, op)?,
        ) else {
            return Ok(());
        };
        let s = Self::seat(g, v, pc, op)?;
        // CR 800.4a, 101.3: a seat that left the game has no pool to add to.
        if departed(g, s) {
            return Ok(());
        }
        // No count adds nothing (CR 106.5). Engine points (`gx-scenario`
        // `mutant::eng_mana`): a computed word adds one unit, or one even
        // when it names none.
        let units = (w >> 16) & 0xff;
        if units == 0 && !gx_state::mutant::on("counted-mana-adds-at-least-one") {
            return Ok(());
        }
        let w = if units == 0 || gx_state::mutant::on("counted-mana-adds-one") {
            (w & !(0xff << 16)) | (1 << 16)
        } else {
            w
        };
        // CR 607.2, 106.1: "one mana of the chosen colour" is the colour the
        // source chose as it entered; a source with no choice adds nothing
        // (CR 106.5).
        let white = gx_state::mutant::on("chosen-colour-mana-is-white");
        let colour = if mana::ty(mana::key_of(w)) == mana::CHOSEN {
            // `ctx.source` is the object reference of the ability's source
            // (CR 113.7), whose mark the colour comes from.
            crate::chosen::marks_resolving(
                g,
                self.stack_obj,
                self.ctx_of(Ctx::Source),
                gx_prog::chosen::one(gx_prog::chosen::kind::COLOUR),
            )
            .col()
            // Engine point (CR 607.2d): wrong, it is white whatever was chosen, or nothing.
            .map_or(white.then_some(0), |c| Some(if white { 0 } else { c }))
        } else {
            None
        };
        // CR 607.2d, 106.6: mana limited to creature spells of the chosen type
        // takes the rank of the creature type the source chose; with none it pays
        // for nothing (ruling of 2022-02-18).
        let rank = if mana::of_type(mana::attr(mana::key_of(w))) {
            let ty = crate::chosen::marks_resolving(
                g,
                self.stack_obj,
                self.ctx_of(Ctx::Source),
                gx_prog::chosen::one(gx_prog::chosen::kind::TYPE),
            )
            .ty();
            let prog = self.work.derive.prog;
            // Engine point (CR 106.6): wrong, a source that chose no type adds nothing.
            if ty == 0 && gx_state::mutant::on("mana-of-no-type-not-added") {
                return Ok(());
            }
            let rank = match ty {
                0 => crate::mana::typed::no_type(prog.typed_mana_asks()),
                _ => prog.creature_rank(ty),
            };
            // A chosen type the program gave no rank (more named types than
            // ranks) is a capacity stall, never mana lost without a word.
            if rank == 0 {
                return Err(ExecError::Staging(pc));
            }
            rank
        } else {
            0
        };
        let Some(w) = crate::mana::resolved_for(w, colour, rank) else {
            return Ok(());
        };
        let w = crate::mana::with_snow(w, self.source_is_snow(g, d, pc)?);
        let w = self.with_source(g, d, (w, s), pc)?;
        self.stage(Event::new(K::AddMana, 0).with_seat(s).with_c(w), pc)?;
        Ok(())
    }

    /// Mana word `w` with what the program's cards ask of its source (CR 106.3), `ctx.source` as it is, as it
    /// was when the ability's costs were paid, or its held LKI row (CR 113.7a).
    #[inline]
    fn with_source<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (w, seat): (u32, u8),
        pc: u16,
    ) -> Result<u32, ExecError>
    where
        G::Derived: Buffer,
    {
        if self.work.derive.prog.mana_sources().is_empty() {
            return Ok(w);
        }
        let src = self.ctx_of(Ctx::Source);
        let from = if src < SEAT_LIMIT {
            0
        } else if let Some(si) = super::live(g, src) {
            self.work
                .derive
                .pull(&*g, d, gx_view::derive::ViewId::Chars)
                .map_err(super::derive_err(pc))?;
            let from = crate::mana::spent::answers_of(self.work.derive.prog, &*d, si as u16);
            self.of_itself(g, (src, seat), from, pc)?;
            from
        } else if let Some(from) = self.source_from {
            // Engine point (CR 106.3, 113.7a): wrong, a source its own cost took away was nothing.
            if gx_state::mutant::on("mana-of-a-gone-source-of-nothing") {
                0
            } else {
                from
            }
        } else {
            let e = crate::act::held_lki(g, self.group, src);
            e.map_or(0, |e| {
                crate::mana::spent::answers(self.work.derive.prog, &e)
            })
        };
        // A permanent that is gone asks nothing of its own mana any more.
        let from = if src >= SEAT_LIMIT && super::live(g, src).is_none() {
            from & !gx_prog::mana_rider::of_itself(self.work.derive.prog.mana_sources())
        } else {
            from
        };
        // No class says so of this mana: a capacity stall, never a unit that keeps quiet about it.
        crate::mana::spent::of_source(self.work.derive.prog, w, from).ok_or(ExecError::Staging(pc))
    }

    /// Notes that the permanent `src`, whose answers are `from`, is the one whose mana `seat` has, for each question
    /// it asks of itself (CR 106.3; `link::PRODUCED`).
    fn of_itself<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        (src, seat): (u32, u8),
        from: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let prog = self.work.derive.prog;
        let asked = from & gx_prog::mana_rider::of_itself(prog.mana_sources());
        for k in (0..8u8).filter(|k| asked >> k & 1 != 0) {
            let made = crate::mana::spent::produce(g, prog, (src, seat, k));
            if let Some((set, clear)) = made.map_err(|()| ExecError::Staging(pc))? {
                for ev in clear {
                    self.stage(ev, pc)?;
                }
                self.stage(set, pc)?;
            }
        }
        Ok(())
    }

    /// Whether `ctx.source` carries the Snow supertype in layered `chars` or
    /// its held LKI row (CR 107.4h, 205.4g, 113.7a).
    fn source_is_snow<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        if let Some(snow) = self.source_snow {
            return Ok(snow);
        }
        let src = self.ctx_of(Ctx::Source);
        if src < SEAT_LIMIT {
            return Ok(false);
        }
        if let Some(si) = super::live(g, src) {
            self.work
                .derive
                .pull(&*g, d, gx_view::derive::ViewId::Chars)
                .map_err(super::derive_err(pc))?;
            return Ok(crate::mana::slot_is_snow(&*d, si as u16));
        }
        Ok(
            crate::act::held_lki(g, self.group, src)
                .is_some_and(|e| crate::mana::entry_is_snow(&e)),
        )
    }

    /// `ADD_COUNTERS` with [`ENTERING_COUNTER`]: stages counters on the object
    /// made by a staged battlefield `ZoneMove` in the current batch (CR 122.6,
    /// 614.1c), put by the controller it enters under (CR 122.6a). Does nothing
    /// if `o` is not made by a staged battlefield move.
    fn entering_counters<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        o: u32,
        cw: u32,
        pc: u16,
    ) -> Result<(), ExecError> {
        if o < SEAT_LIMIT {
            return Err(ExecError::Operand {
                pc,
                op: Opcode::AddCounters,
            });
        }
        let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
        if !crate::act::entering::made(g, staged, staged.len(), o) {
            return Ok(());
        }
        let seat = crate::act::entering::chosen::chooser_in(g, staged, staged.len(), o)
            .unwrap_or(self.ctx_of(Ctx::Controller) as u8);
        let ev = Event::new(K::AddCounters, 0)
            .with_a(o)
            .with_c(cw)
            .with_b(self.ctx_of(Ctx::Source))
            .with_seat(seat);
        self.stage(ev, pc)
    }

    /// Resolves the counter immediate `b` of `ADD_COUNTERS`/`REMOVE_COUNTERS` into
    /// `(raw_kind, putting_seat)` (CR 122.6, 608.2d). Returns `Ok(None)` when the
    /// named kind or putting seat is absent.
    fn counter_kind_and_putter<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
        b: Arg,
        (pc, op): (u16, Opcode),
    ) -> Result<Option<(u16, u8)>, ExecError> {
        let raw_arg = Self::imm(b);
        let putter_reg = (op == Opcode::AddCounters)
            .then(|| gx_prog::op::counter_putter(raw_arg))
            .flatten();
        let b_kind = if op == Opcode::AddCounters {
            raw_arg & gx_prog::op::COUNTER_KIND_MASK
        } else {
            raw_arg
        };
        let Some(raw) = self.counter_named(routine, b_kind, (pc, op))? else {
            return Ok(None);
        };
        let putter = if let Some(reg) = putter_reg
            && !gx_state::mutant::on("add-counters-putter-is-controller")
        {
            let Some(seat_val) = self.val(routine, Arg::Reg(reg), pc, op)? else {
                return Ok(None);
            };
            let s = Self::seat(g, seat_val, pc, op)?;
            if departed(g, s) {
                return Ok(None);
            }
            s
        } else {
            self.ctx_of(Ctx::Controller) as u8
        };
        Ok(Some((raw, putter)))
    }

    /// `ADD_COUNTERS`/`REMOVE_COUNTERS`: CR 122.1 puts them on a permanent or
    /// a player; a negative count does nothing (CR 107.1b).
    pub(super) fn counters<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let (Some(o), Some(n)) = (self.val(routine, a, pc, op)?, self.val(routine, c, pc, op)?)
        else {
            return Ok(());
        };
        let Some((raw, putter)) = self.counter_kind_and_putter(g, routine, b, (pc, op))? else {
            return Ok(());
        };
        if raw == KINDS_OF_COUNTER && op == Opcode::AddCounters {
            return self.put_counters_of(g, (o, n), putter, pc);
        }
        let scaled = raw == EACH_KIND_COUNTER;
        let (entering, id) = Self::counter_id(op, if scaled { 0 } else { raw });
        let count = amount(n);
        // CR 701.34a: counter id 0 of an `ADD_COUNTERS` is "one of each kind
        // the target already has" (proliferate), staged one row per kind.
        let every = id == 0 && (op == Opcode::AddCounters || scaled) && !entering;
        if (id == 0 && !every) || id > 0xff || count > 0xFFFF {
            return Err(ExecError::Operand { pc, op });
        }
        if count == 0 {
            return Ok(());
        }
        if op == Opcode::AddCounters && self.second_dropped() {
            return Ok(());
        }
        let cw = u32::from(id) | count << 8;
        if entering {
            return self.entering_counters(g, o, cw, pc);
        }
        let kind = if op == Opcode::AddCounters {
            K::AddCounters
        } else {
            K::RemoveCounters
        };
        // CR 609.3, 122.1: of one kind no more come off than are there; a trigger may ask how many.
        let off = op == Opcode::RemoveCounters && !every;
        let mut kinds = [0u8; 256];
        let mut held = 0usize;
        let ev = if o < SEAT_LIMIT {
            let s = Self::seat(g, o, pc, op)?;
            // CR 800.4a, 101.3: a departed seat takes no counters. An object
            // operand keeps its own `live` test below.
            if departed(g, s) {
                return Ok(());
            }
            if every {
                held = super::counters::seat_kinds_on(g, usize::from(s), &mut kinds);
            }
            let there = super::counters::seat_counter(g, usize::from(s), id as u8);
            let n = if off { count.min(there) } else { count };
            if n == 0 {
                return Ok(());
            }
            let cw = u32::from(id) | n << 8;
            self.on_seat(Event::new(kind, 0).with_c(cw), s)
        } else {
            let Some(si) = live_existing(g, o) else {
                return Ok(());
            };
            // CR 122.1: a counter is never put on or removed from an ability.
            if g.regions()
                .slots
                .get(si)
                .is_none_or(|s| s.stack_source != 0)
            {
                return Ok(());
            }
            if every {
                held = super::counters::kinds_on(g, si, &mut kinds);
            }
            let mut cw = cw;
            if off {
                let there = super::counters::counters_on(g, si, id as u8);
                let more = gx_state::mutant::on("removed-counters-are-the-asked");
                let n = if more { count } else { count.min(there) };
                if n == 0 {
                    return Ok(());
                }
                cw = u32::from(id) | n << 8;
            }
            self.by_seat(Event::new(kind, 0).with_a(o).with_c(cw), putter)
        };
        let each = every.then_some((kinds.get(..held).unwrap_or(&[]), count, scaled));
        self.stage_kinds(g, (ev, o), each, pc)
    }

    /// `ev`, a counter row on player `s`: the object that puts or removes them rides in `b` (CR 122.6), and
    /// `seat` is the seat that holds them.
    fn on_seat(&self, ev: Event, s: u8) -> Event {
        ev.with_seat(s).with_b(self.ctx_of(Ctx::Source))
    }

    /// The event of putting the counters `cw` on `to`, a seat or an object.
    pub(super) fn put_event(&self, to: u32, cw: u32) -> Event {
        let ev = Event::new(K::AddCounters, 0).with_c(cw);
        match to < SEAT_LIMIT {
            true => self.on_seat(ev, to as u8),
            false => self.by_controller(ev.with_a(to)),
        }
    }

    /// `ev`, a counter row on an object, with the source that puts or removes
    /// the counters in `b` and the player who does in `seat`: the ability's
    /// controller (CR 122.6, 122.6a; a move is a removal and a put, CR 122.5).
    pub(super) fn by_controller(&self, ev: Event) -> Event {
        self.by_seat(ev, self.ctx_of(Ctx::Controller) as u8)
    }

    /// `ev`, a counter row on an object, crediting `seat` as the player who puts
    /// or removes the counters (CR 122.6, 122.6a).
    pub(super) fn by_seat(&self, ev: Event, seat: u8) -> Event {
        let ev = ev.with_b(self.ctx_of(Ctx::Source));
        // Engine points (`gx-scenario` `eng_counter_putter`): the row names no
        // seat, so "you put" or "you remove" hears the active player.
        let none = if ev.event_kind() == Some(K::AddCounters) {
            gx_state::mutant::on("add-counters-op-names-no-putter")
        } else {
            gx_state::mutant::on("remove-counters-op-names-no-remover")
        };
        if none { ev } else { ev.with_seat(seat) }
    }

    /// Stages `ev`, or (`each`, an id 0 `ADD_COUNTERS`) one row per kind: each kind
    /// in `kinds` gets `count`, or with `scaled` (CR 701.10e) `count` times the number
    /// of that kind `o` holds; a zero or oversize number stages nothing.
    fn stage_kinds<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (ev, o): (Event, u32),
        each: Option<(&[u8], u32, bool)>,
        pc: u16,
    ) -> Result<(), ExecError> {
        let Some((kinds, count, scaled)) = each else {
            return self.stage(ev, pc);
        };
        for &k in kinds {
            let each = if scaled {
                let has = if o < SEAT_LIMIT {
                    super::counters::seat_counter(g, o as usize, k)
                } else {
                    let si = live_existing(g, o).unwrap_or(0);
                    super::counters::counters_on(g, si, k)
                };
                has.saturating_mul(count)
            } else {
                count
            };
            if each > 0 && each <= 0xFFFF {
                self.stage(ev.with_c(u32::from(k) | each << 8), pc)?;
                // Mutant: only the first kind the object holds is doubled.
                if scaled && gx_state::mutant::on("each-kind-doubles-first-only") {
                    break;
                }
            }
        }
        Ok(())
    }

    /// Splits the counter operand `raw` into the entering flag and the id.
    fn counter_id(op: Opcode, raw: u16) -> (bool, u16) {
        let entering = op == Opcode::AddCounters && raw & ENTERING_COUNTER != 0;
        (
            entering,
            if entering {
                raw & !ENTERING_COUNTER
            } else {
                raw
            },
        )
    }

    /// The engine point `second-placement-dropped` (CR 608.2f, 122.1): a counter
    /// put after another event is staged in the open batch is dropped.
    fn second_dropped(&self) -> bool {
        self.open && self.staged > 0 && gx_state::mutant::on("second-placement-dropped")
    }
}
