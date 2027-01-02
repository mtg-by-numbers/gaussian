//! `gx-core::exec` DELAY, REFLEX (CR 603.7, 603.12): the delayed lane's family.
//!
//! - `DELAY routine, filter, key` writes one delayed record (`DelayedAdd`,
//!   CR 603.7) for the resolving ability's source and controller (603.7d,
//!   603.7e). `routine` is the effect routine the trigger runs when it
//!   fires; `filter` the observe step's subject filter (`trig_index::filter`
//!   bits); `key` packs the event kind in bits 0 to 6, "once" in bit 7 (a
//!   delayed trigger fires once, CR 603.7b) and the qualifier in bits 8 to 15
//!   (a step's number plus one). A record with no turn limit lasts until it fires.
//!   A compiled card's trigger has filter `gx_prog::delayed::PROGRAM`: its
//!   `routine` is the running routine's effect part that grants the card's
//!   unprinted trigger row (the row's routine id is the program's), the event
//!   kind and qualifier come from that row, and `key` is
//!   `gx_prog::delayed`'s: "this turn" sets `expires` to this turn (CR 603.7b),
//!   and "named" takes the object `LINK` wrote under the key's link id, so
//!   only an event naming it triggers the record (CR 603.7c); with no such
//!   link (an illegal target, CR 608.2b) no record is made. "held"
//!   (`gx_prog::delayed::HELD`, beside "named" what the effect is about) reads the
//!   live objects from the set register the key names and writes one
//!   `LinkSet` row (`link::HELD_ID`, value = the record's delayed row) per
//!   member in the `DelayedAdd` batch, up to `stack_word::MAX_GROUP` (320)
//!   members (more fails by name with `ExecError::Staging`). An engine return that holds one
//!   object names it instead (`Delayed.named`). With "keep" (`gx_prog::delayed::KEEP`)
//!   an object that is gone already is kept as its last-known row, in `Delayed.named_lki` (CR 608.2h). "number"
//!   (`gx_prog::delayed::NUMBER`) keeps the number in the register the key names, in `Delayed.number`,
//!   which is the amount of the trigger's pending row. "first" (`gx_prog::delayed::FIRST`) keeps the
//!   source's card number there, and makes no record when the controller has one of that routine and
//!   card (CR 702.192a): the record never ends, so it is the memory of the first time. "turn"
//!   (`gx_prog::delayed::TURN`) keeps there the one turn it waits for (`trigger::its_turn`).
//! - `REFLEX routine, set?` pends routine `routine` of the resolving ability's
//!   source for its controller at once (CR 603.12), in a batch of its own.
//!   With `gx_prog::delayed::PART` set, the rest names the running routine's
//!   `GrantTrigger` effect part, resolved to its unprinted row's routine as
//!   for `DELAY`'s `PROGRAM` filter. With `gx_prog::delayed::AMOUNT` also set,
//!   the register its bits above `AMOUNT_SHIFT` name holds the amount the row
//!   carries ("that much", read as `ctx.event_n`).
//!
//! `DELAY` takes the link row `LINK` wrote for the routine and clears it in the
//! `DelayedAdd`'s batch (CR 610.3): `Delayed.named` is then the only record of
//! the exiled or phased-out object.
//!
//! Both write straight through `gx-core::trigger`, so they need no open batch.
//!
//! Cost: one record emit per op; none when absent.

use gx_prog::delayed;
use gx_prog::op::{Arg, Ctx, Opcode};
use gx_state::event::emit::{NO_LKI, lowest_free};
use gx_state::event::{EmitStore, EventKind, next_batch, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::{self, ObjRef};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};
use super::At;
use crate::act;
use crate::trigger::{self, TrigError, link};

/// Mask of the `routine` operand: below `trig_index::ABILITY_RECORD` (from the
/// engine mark registry).
use crate::marks::routine::{ROUTINE, UNTIL_PHASE_IN_TAPPED, UNTIL_RETURN, UNTIL_RETURN_HAND};

/// A non-program `DELAY` key bit: the record holds the live objects of the set
/// register in bits 12 to 14 (CR 603.7c), as [`delayed::HELD`] does for a card;
/// the qualifier then has bits 8 to 11 only.
pub const HELD_ENGINE: u32 = 1 << 15;

/// The objects a record holds, and how many they are.
type HeldSet = ([u32; stack_word::MAX_GROUP], usize);

/// The exec error of a refused trigger-record write at `pc`.
fn refused(pc: u16, e: TrigError) -> ExecError {
    match e {
        TrigError::Emit(err) => ExecError::Emit { pc, row: 0, err },
        _ => ExecError::Staging(pc),
    }
}

impl Exec<'_> {
    /// The trigger row a compiled card's `DELAY` names (`gx_prog::delayed`):
    /// the routine id the running routine's effect part `part` grants, and
    /// that row's event kind and qualifier (as `trig_index` keys a printed
    /// row of the same shape).
    fn program_row<G: EmitStore + Source>(
        &self,
        g: &mut G,
        part: u16,
        source: u32,
        pc: u16,
    ) -> Result<(u16, u8, u8), ExecError> {
        let bad = ExecError::Operand {
            pc,
            op: gx_prog::op::Opcode::Delay,
        };
        let prog = self.work.derive.prog;
        let rid = self.routine_id(g);
        let routine = u8::try_from(part)
            .ok()
            .and_then(|k| prog.part(rid, k))
            .filter(|p| p.op == gx_view::ce::part::Op::GrantTrigger)
            .and_then(|p| u16::try_from(p.arg).ok())
            .filter(|&r| r & !ROUTINE == 0)
            .ok_or(bad)?;
        let t = prog.trigger_by_routine(routine).ok_or(bad)?;
        let e = gx_view::trig_index::program_entry(&t, source).0;
        Ok((routine, e.kind, e.qualifier))
    }

    /// Runs REFLEX with its second operand (CR 603.12, 608.2c): the live objects of the set register it
    /// names go along as the trigger's event group. Whether the instruction was done is the program's guard.
    fn reflex_along<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (arg, along): (u16, Arg),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = Opcode::Reflex;
        // A set register + 1, or left out.
        let along = if let Arg::Imm(s) = along { s } else { 0 };
        let Some(reg) = along.checked_sub(1) else {
            let one = [self.event_object(g)];
            let group = if one == [0] { &[][..] } else { &one };
            return self.reflex_step::<J, L, G>(g, d, log, (arg, group), pc);
        };
        let reg = u8::try_from(reg).map_err(|_| ExecError::Operand { pc, op })?;
        let (set, n) = self.collect_held_set(g, reg, pc, op)?;
        // Engine points (CR 603.12, 608.2c), wrong: only the first of them goes along; or none does.
        let n = if gx_state::mutant::on("reflexive-carries-one") {
            n.min(1)
        } else {
            n
        };
        let group = set.get(..n).ok_or(ExecError::Staging(pc))?;
        let group = if gx_state::mutant::on("reflexive-carries-none") {
            &[]
        } else {
            group
        };
        self.reflex_step::<J, L, G>(g, d, log, (arg, group), pc)
    }

    /// Runs REFLEX (CR 603.12): pends routine `arg` of the resolving
    /// ability's source for its controller; with `gx_prog::delayed::PART`
    /// set, `arg` names the running routine's effect part that grants a
    /// compiled card's unprinted row, resolved as `DELAY`'s `PROGRAM` row.
    fn reflex_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (arg, group): (u16, &[u32]),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let slot = |x: Ctx| self.ctx.slots.get(x as usize).copied().unwrap_or(0);
        let (source, controller) = (slot(Ctx::Source), slot(Ctx::Controller) as u8);
        // Engine points (CR 603.12, 603.12a): wrong, the reflexive trigger is
        // never made; or one is made per source however many times it happened.
        if gx_state::mutant::on("reflexive-never-made")
            || gx_state::mutant::on("reflexive-once") && reflexive_waiting(g, source)
        {
            return Ok(());
        }
        // CR 603.12, 107.1b: the amount the row carries, named by a register.
        let amount = if arg & (delayed::PART | delayed::AMOUNT) == delayed::PART | delayed::AMOUNT {
            let at = usize::from(arg >> delayed::AMOUNT_SHIFT & 7);
            self.regs.r.get(at).copied().unwrap_or(0)
        } else {
            0
        };
        let routine = if arg & delayed::PART != 0 {
            let part = arg & 0xFF;
            self.program_row(g, part, source, pc)?.0
        } else {
            arg
        };
        if routine & !ROUTINE != 0 {
            let op = gx_prog::op::Opcode::Reflex;
            return Err(ExecError::Operand { pc, op });
        }
        // CR 603.12, 603.2: "that player" of the second trigger is the first
        // one's event player (a step's player, a damaged player).
        let seat = Some(crate::trigger::player::event_seat(g, self.stack_obj))
            .filter(|&s| s < gx_prog::filter::NO_EVENT_PLAYER)
            // Engine point (CR 603.12, 603.2): wrong, the second trigger is about no player.
            .filter(|_| !gx_state::mutant::on("reflexive-names-no-player"));
        let defending = crate::control::combat::defended::handed_on(g, source, self.stack_obj);
        trigger::reflexive_group::<J, L, G>(
            g,
            d,
            log,
            (source, routine, controller),
            amount,
            (seat, defending, group),
        )
        .map_err(|e| refused(pc, e))
    }

    /// The object the resolving trigger's event group holds, `0` when it
    /// has none (CR 603.12: the reflexive trigger reads "that creature" of the
    /// first one, which may have left by now, CR 608.2h).
    fn event_object<G: EmitStore + ?Sized>(&self, g: &mut G) -> u32 {
        let Some((first, 1)) = self.group_run(g) else {
            // CR 615.5: a text right after damage is about an object that it names, or a player.
            // Engine point (CR 603.12), wrong: the trigger that such a text makes is about nothing.
            if gx_state::mutant::on("trigger-of-a-text-about-nothing") {
                return 0;
            }
            let about = crate::control::replace::replaced(g);
            return about.filter(|&o| o >= crate::exec::SEAT_LIMIT).unwrap_or(0);
        };
        Self::group_member_at(g, first)
            .filter(|o| o.incarnation != 0)
            .map_or(0, ObjRef::to_u32)
    }

    /// Collects the live objects in set register `reg` for a [`delayed::HELD`]
    /// `DELAY` (CR 603.7c, 400.7). Fails with `ExecError::Staging(pc)` if more
    /// than `stack_word::MAX_GROUP` (320) live objects are in the set.
    fn collect_held_set<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        reg: u8,
        pc: u16,
        op: Opcode,
    ) -> Result<HeldSet, ExecError> {
        let (t, base) = self.set_reg(g, Arg::Imm(u16::from(reg)), pc, op)?;
        let mut members = [0u32; stack_word::MAX_GROUP];
        let mut count = 0usize;
        let mut si = 0usize;
        while let Some(o) = Self::member_from(g, t, base, si) {
            let r = ObjRef::from_u32(o);
            si = usize::from(r.slot) + 1;
            if r.incarnation == 0 || store::resolve(g.regions().slots, r).is_none() {
                continue;
            }
            let Some(dst) = members.get_mut(count) else {
                return Err(ExecError::Staging(pc));
            };
            *dst = o;
            count += 1;
        }
        Ok((members, count))
    }

    /// The live objects a `DELAY` key holds, if it holds any (CR 603.7c): a
    /// card's [`delayed::HELD`] key, or an engine routine's [`HELD_ENGINE`]
    /// bit with its register in bits 12 to 14.
    fn held_of_key<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        (program, key): (bool, u32),
        pc: u16,
        op: Opcode,
    ) -> Result<Option<HeldSet>, ExecError> {
        let bad = ExecError::Operand { pc, op };
        let engine = !program && key & HELD_ENGINE != 0;
        // Engine point (CR 603.7c, wrong): a trigger that follows one object holds nothing beside it.
        if program
            && key & u32::from(delayed::NAMED) != 0
            && gx_state::mutant::on("followed-trigger-holds-nothing")
        {
            return Ok(None);
        }
        if !engine && !(program && key & u32::from(delayed::HELD) != 0) {
            return Ok(None);
        }
        let reg = if engine {
            u8::try_from((key >> 12) & 7).ok().filter(|&r| r <= 5)
        } else {
            delayed::held_of(key as u16)
        };
        let set = self.collect_held_set(g, reg.ok_or(bad)?, pc, op)?;
        Ok(Some(set))
    }

    /// The last-known row of the resolving trigger's event object, for a key that
    /// `keeps` one ([`delayed::KEEP`]) and whose object is gone (CR 603.7c, 608.2h); [`NO_LKI`] while it is live.
    /// `DelayedAdd` takes the record's own reference to it (D17).
    fn kept_row<G: EmitStore + ?Sized>(&self, g: &mut G, keeps: bool) -> u16 {
        if !keeps {
            return NO_LKI;
        }
        // Engine point (CR 608.2h): wrong, an object that is gone is not kept.
        if gx_state::mutant::on("held-gone-object-forgotten") {
            return NO_LKI;
        }
        let Some((first, 1)) = self.group_run(g) else {
            return NO_LKI;
        };
        let member = g.regions().targets.get(first).copied();
        member
            .filter(|m| m.incarnation == 0)
            .map_or(NO_LKI, |m| m.slot)
    }

    /// The last-known row a program record begins with, and its flag: the object it follows when that is
    /// kept (`link::KEPT`), else its source when that is gone already.
    fn lki_row<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        (program, key): (bool, u32),
        routine: u16,
        source: u32,
    ) -> (u16, u8) {
        if !program {
            return (NO_LKI, 0);
        }
        match self.kept_row(g, delayed::keeps(key as u16)) {
            NO_LKI => (self.source_row(g, routine, source), 0),
            row => (row, link::KEPT),
        }
    }

    /// The last-known row of `source` that the resolving ability holds, for a delayed trigger of
    /// `routine` that reads it, when the source is gone already (CR 603.7d, 608.2h); [`NO_LKI`] while it
    /// is there: `act::delayed_source` then takes it as it leaves.
    pub(in crate::exec) fn source_row<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: u16,
        source: u32,
    ) -> u16 {
        use gx_state::event::push_ability::LKI_MASK;
        let r = g.regions();
        let gone = store::resolve(r.slots, ObjRef::from_u32(source)).is_none();
        if source == 0 || !gone || !act::delayed_source::reads(self.work.derive.prog, routine) {
            return NO_LKI;
        }
        store::resolve(r.slots, ObjRef::from_u32(self.stack_obj))
            .and_then(|si| r.slots.get(usize::from(si)))
            .filter(|s| s.stack_source == source)
            .and_then(|s| (s.cast_flags & LKI_MASK).checked_sub(1))
            .unwrap_or(NO_LKI)
    }

    /// Resolves a non-held delayed record's linked object and whether it is
    /// phased out on the battlefield (`PHASE_UNTIL`, CR 610.3, 610.4a).
    fn find_delay_link<G: EmitStore + ?Sized>(
        g: &mut G,
        held: bool,
        program: bool,
        named_key: bool,
        link_key: u16,
        source: u32,
    ) -> (Option<usize>, u32, bool) {
        // CR 603.7c: a held set is the record's own; a link names only the object its event is about.
        if held && !named_key {
            return (None, 0, false);
        }
        let r = g.regions();
        let found = if crate::control::step::none_used(r.links_free, r.links.len())
            || (program && !named_key)
        {
            None
        } else {
            link::find_for_delay(
                r.links,
                r.links_free,
                r.delayed,
                r.delayed_free,
                link_key,
                link::tag(source),
            )
        };
        let named = found.map_or(0, |(_, owner)| owner);
        let phased = crate::control::phasing::is_out(g, named);
        (found.map(|(row, _)| row), named, phased)
    }

    /// Whether what a return holds, a set or the object `one`, is phased out: the record keeps it out
    /// until its event (CR 610.4a).
    fn holds_out<G: EmitStore + ?Sized>(g: &mut G, held: Option<&HeldSet>, one: u32) -> bool {
        let first = held.and_then(|(m, n)| m.get(..*n)?.first().copied());
        crate::control::phasing::is_out(g, first.unwrap_or(one))
    }

    /// [`Exec::held_of_key`], or the one object an engine return holds: the record names it, so it
    /// takes no row of the links pool (CR 610.3). Only a set, as the two cards of a melded permanent
    /// (CR 713.8c), is held.
    fn held_or_one<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        key: (bool, u32),
        until: bool,
        (pc, op): (u16, Opcode),
    ) -> Result<(Option<HeldSet>, u32), ExecError> {
        let mut held = self.held_of_key(g, key, pc, op)?;
        // Engine point (CR 713.8c): wrong, one of the two cards of a melded permanent is held.
        if let Some((_, n @ 2..)) = &mut held
            && gx_state::mutant::on("held-pile-is-one-card")
        {
            *n = 1;
        }
        match held {
            Some((m, 1)) if until => Ok((None, m.first().copied().unwrap_or(0))),
            held => Ok((held, 0)),
        }
    }

    /// The flags of a record that holds a set: one exiled until the source leaves comes back by
    /// itself (CR 610.3, 610.3d). A return at the beginning of a step is a delayed triggered
    /// ability, which ends with its controller (CR 603.7, 800.4d).
    const fn held_flags(until: bool, kind: u8) -> u8 {
        let step = kind == EventKind::StepBegin as u8;
        if until && !step {
            link::HELD | link::UNTIL
        } else {
            link::HELD
        }
    }

    /// The flags that say what a record follows and when it ends: of the program's operand `filter` (`None` for an
    /// engine routine), its `key`, and whether something is `named`.
    fn end_flags(filter: Option<u16>, key: u32, named: bool) -> u8 {
        let has = |bits: u16| key & u32::from(bits);
        let mut flags = ((key >> 7) & 1) as u8;
        let named_key = filter.is_some() && has(delayed::NAMED) != 0;
        if named_key {
            flags |= link::NAMED;
        } else if named {
            flags |= link::UNTIL;
        }
        let until = has(delayed::PLAYER | delayed::UNTIL_TURN) == u32::from(delayed::UNTIL_TURN);
        if filter.is_some() && !named_key && until {
            flags |= link::UNTIL_TURN;
        }
        if filter.is_some_and(|f| f & delayed::DEALT_TO != 0) {
            flags |= link::DEALT_TO;
        }
        flags
    }

    /// The last turn the record lasts: this one for "this turn" (CR 603.7b, 514.2), or the end of
    /// this combat (CR 511.3).
    fn expiry<G: EmitStore + ?Sized>(g: &mut G, (program, filter): (bool, u16), key: u32) -> u16 {
        if program && filter & delayed::THIS_COMBAT != 0 {
            return delayed::COMBAT_ENDS;
        }
        // Engine point (CR 603.7b): "this turn" is never read, so it lasts.
        if program
            && key & u32::from(delayed::THIS_TURN) != 0
            && !gx_state::mutant::on("delayed-this-turn-lasts")
        {
            u16::try_from(g.regions().turn_plan.turn_no).unwrap_or(u16::MAX - 2)
        } else {
            u16::MAX
        }
    }

    /// The seat a [`delayed::PLAYER`] key keeps, as `seat + 1`; `None` for no seat.
    #[cold]
    #[inline(never)]
    fn kept_player<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        (program, key, named_key): (bool, u32, bool),
    ) -> Option<u8> {
        if !program || key & u32::from(delayed::PLAYER) == 0 {
            return Some(0);
        }
        let reg = delayed::player_of(key as u16).filter(|_| !named_key)?;
        let seat = u8::try_from(self.regs.r.get(usize::from(reg)).copied()?).ok()?;
        (usize::from(seat) < g.regions().n).then_some(seat + 1)
    }

    /// The seat and the number the record keeps ([`Self::kept_player`], [`Self::kept_card`],
    /// [`Self::kept_turn`]).
    #[inline]
    fn kept_with<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        (program, key, named_key, routine): (bool, u32, bool, u16),
        by: (u32, u8),
    ) -> Option<(u8, u16)> {
        let player = self.kept_player(g, (program, key, named_key))?;
        // CR 603.7a: no such turn was added, and there is nothing to wait for.
        let turn = self.kept_turn(g, (program, key), routine)?;
        Self::kept_card(g, (program, key, routine), by).map(|card| (player, card.max(turn)))
    }

    /// The card number a [`delayed::FIRST`] key keeps, `Some(0)` for another key; `None` when
    /// `controller` has a record of the same routine and card already: a spell with this name has
    /// resolved before (CR 702.192a).
    #[inline]
    fn kept_card<G: EmitStore + ?Sized>(
        g: &mut G,
        (program, key, routine): (bool, u32, u16),
        (source, controller): (u32, u8),
    ) -> Option<u16> {
        if !program || !delayed::is_first(key as u16) {
            return Some(0);
        }
        Self::first_card(g, routine, (source, controller))
    }

    /// [`Self::kept_card`] of a key that has the bit.
    #[cold]
    #[inline(never)]
    fn first_card<G: EmitStore + ?Sized>(
        g: &mut G,
        routine: u16,
        (source, controller): (u32, u8),
    ) -> Option<u16> {
        let r = g.regions();
        let slot = usize::from(ObjRef::from_u32(source).slot);
        let card = r.slots.get(slot).map(|s| s.card).filter(|&c| c != 0)?;
        let live = |i: usize| {
            r.delayed_free
                .get(i / 32)
                .is_some_and(|w| w >> (i % 32) & 1 == 0)
        };
        let again = r.delayed.iter().enumerate().any(|(i, x)| {
            live(i) && x.routine == routine && x.controller == controller && x.number == card
        });
        // Engine point (CR 702.192a): wrong, every spell of the name makes one more trigger.
        (!again || gx_state::mutant::on("paradigm-every-time")).then_some(card)
    }

    /// The turn a [`delayed::TURN`] key keeps (`trigger::its_turn`), `Some(0)` for another key; `None`
    /// when the turn it would wait for was not added.
    #[inline]
    fn kept_turn<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        (program, key): (bool, u32),
        routine: u16,
    ) -> Option<u16> {
        if !program || !delayed::is_turn(key as u16) {
            return Some(0);
        }
        let prog = self.work.derive.prog;
        trigger::its_turn::kept(g, prog, &prog.trigger_cond(routine))
    }

    /// The number a [`delayed::NUMBER`] key keeps (CR 603.7c, 608.2h); one below 0 is 0
    /// (CR 107.1b). One the record has no room for fails by name, and is never cut off.
    fn kept_number(&self, program: bool, key: u32, pc: u16) -> Result<u16, ExecError> {
        let Some(reg) = delayed::number_of(key as u16).filter(|_| program) else {
            return Ok(0);
        };
        let n = self.regs.r.get(usize::from(reg)).copied().unwrap_or(0) as i32;
        u16::try_from(n.max(0)).map_err(|_| ExecError::Staging(pc))
    }

    /// Emits `DelayedAdd`, any held-object `LinkSet` rows, and any consumed
    /// `LinkClear` in one batch.
    fn emit_delayed<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        rec: &Delayed,
        held_set: Option<HeldSet>,
        link_row: Option<usize>,
        pc: u16,
    ) -> Result<(), ExecError> {
        let held_row = if held_set.is_some() {
            let r = g.regions();
            lowest_free(r.delayed_free, r.delayed.len())
        } else {
            None
        };
        let batch = next_batch(g).map_err(|err| ExecError::Emit { pc, row: 0, err })?;
        trigger::delay::<J, L, G>(g, d, log, rec, batch).map_err(|e| refused(pc, e))?;
        if let Some((members, count)) = held_set
            && count > 0
        {
            let row = held_row
                .and_then(|r| u16::try_from(r).ok())
                .ok_or(ExecError::Staging(pc))?;
            let slice = members.get(..count).ok_or(ExecError::Staging(pc))?;
            trigger::held::set_rows::<J, L, G>(g, d, log, (slice, row, batch))
                .map_err(|e| refused(pc, e))?;
        }
        match link_row {
            Some(row) => trigger::link::clear::<J, L, G>(g, d, log, (row, batch)),
            None => Ok(()),
        }
        .map_err(|e| refused(pc, e))
    }

    /// Runs one of DELAY, REFLEX (CR 603.7, 603.12).
    pub(super) fn delay_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = chance;
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, b, c] = ins.args;
        self.need_flush(pc)?;
        if op == gx_prog::op::Opcode::Reflex {
            return self.reflex_along::<J, L, G>(g, d, log, (Self::imm(a), b), pc);
        }
        let routine = Self::imm(a);
        if routine & !ROUTINE != 0 {
            return Err(ExecError::Operand { pc, op });
        }
        let slot = |x: Ctx| self.ctx.slots.get(x as usize).copied().unwrap_or(0);
        let (source, controller) = (slot(Ctx::Source), slot(Ctx::Controller) as u8);
        let controller = wrong_controller(g, controller);
        let Some(filter) = self.val(at.routine, b, pc, op)? else {
            return Ok(());
        };
        let Some(key) = self.val(at.routine, c, pc, op)? else {
            return Ok(());
        };
        let filter = u16::try_from(filter).map_err(|_| ExecError::Operand { pc, op })?;
        let program = delayed::is_program(filter);
        if !program && filter & delayed::PROGRAM != 0 {
            return Err(ExecError::Operand { pc, op });
        }
        let (routine, kind, qualifier) = if program {
            // Engine point (CR 605.3b, 603.7): when a non-stack mana ability
            // (`stack_obj == 0`) carries an explicit routine id, drop the
            // delayed trigger as if `explicit_routine` were omitted so the
            // scenario fails on the missing trigger fact rather than a refused
            // activation.
            if gx_state::mutant::on("nonstack-mana-routine-omitted")
                && self.stack_obj == 0
                && self.explicit_routine.is_some()
            {
                return Ok(());
            }
            self.program_row(g, routine, source, pc)?
        } else {
            let q = if key & HELD_ENGINE != 0 { 0xF } else { 0xFF };
            (routine, (key & 0x7F) as u8, ((key >> 8) & q) as u8)
        };
        if program && key > u32::from(u16::MAX) {
            return Err(ExecError::Operand { pc, op });
        }
        let named_key = program && key & u32::from(delayed::NAMED) != 0;
        let until = until_return((program, filter), routine);
        let (held_set, one) = self.held_or_one(g, (program, key), until, (pc, op))?;
        let haunt = program && filter & delayed::SOURCE_HELD != 0;
        let link_key = if named_key {
            delayed::link_of(key as u16)
        } else {
            routine
        };
        let (link_row, named, phase_until) =
            Self::find_delay_link(g, held_set.is_some(), program, named_key, link_key, source);
        let named = named.max(one);
        // CR 608.2b: the object the trigger follows is an illegal target now,
        // so no link names it and no trigger is made for it.
        if named_key && named == 0 {
            return Ok(());
        }
        let (mut source, mut held_set, mut controller) = (source, held_set, controller);
        if haunt {
            let Some((e, c)) = haunt_exiled(g, held_set.as_ref(), controller) else {
                return Ok(());
            };
            (source, held_set, controller) = (e, None, c);
        }
        // CR 603.7c: the seat kept; none in the register (CR 608.2b) makes no record. CR 702.192a: nor
        // does a time that is not the first; CR 603.7a: nor one that waits for a turn that was not added.
        let keys = (program, key, named_key, routine);
        let Some((player, kept_no)) = self.kept_with(g, keys, (source, controller)) else {
            return Ok(());
        };
        let (named_lki, kept) = self.lki_row(g, (program, key), routine, source);
        let mut flags = kept | Self::end_flags(program.then_some(filter), key, named != 0);
        if held_set.is_some() {
            flags |= Self::held_flags(until, kind);
        }
        let phase_until =
            phase_until || flags & link::UNTIL != 0 && Self::holds_out(g, held_set.as_ref(), one);
        flags |= u8::from(phase_until) * link::PHASE_UNTIL;
        let expires = Self::expiry(g, (program, filter), key);
        let rec = Delayed {
            source,
            named,
            routine,
            subject_filter: if program { delayed::PROGRAM } else { filter },
            named_lki,
            expires,
            kind,
            qualifier,
            controller,
            flags,
            player,
            reserve: u8::from(haunt),
            number: self.kept_number(program, key, pc)?.max(kept_no),
        };
        Self::emit_delayed::<J, L, G>(g, d, log, &rec, held_set, link_row, pc)?;
        // Engine points: the one-shot effect also does what the delayed trigger says,
        // at once (CR 610.2); "the next turn's upkeep" made in an upkeep is this one's
        // (CR 603.7b). The routine is pended now.
        let upkeep = g.regions().turn_plan.cursor == crate::control::step::id::UPKEEP;
        if gx_state::mutant::on("delayed-effect-also-now")
            || (upkeep && gx_state::mutant::on("delayed-next-upkeep-is-this-one"))
        {
            trigger::reflexive_for::<J, L, G>(g, d, log, (source, routine, controller), 0, None)
                .map_err(|e| refused(pc, e))?;
        }
        Ok(())
    }
}

/// The exiled card and trigger controller for a Haunt delayed trigger (CR 702.55c, 113.8):
/// the single live card moved into exile and its owner, or `None` if it did not reach exile.
fn haunt_exiled<G: EmitStore + ?Sized>(
    g: &mut G,
    held: Option<&([u32; 320], usize)>,
    ability_ctrl: u8,
) -> Option<(u32, u8)> {
    let raw = held.filter(|&&(_, n)| n >= 1)?.0[0];
    let exiled = ObjRef::from_u32(raw);
    let owner = g
        .regions()
        .slots
        .get(usize::from(exiled.slot))
        .filter(|s| s.incarnation == exiled.incarnation)
        .map(|s| s.owner())?;
    // Engine point (CR 702.55c, 113.8): wrong, the haunt ability's controller
    // controls the exiled card's trigger instead of the card's owner.
    let ctrl = if gx_state::mutant::on("haunt-trigger-uses-ability-controller") {
        ability_ctrl
    } else {
        owner
    };
    Some((raw, ctrl))
}

/// Whether a record runs `routine` by itself right after its event (CR 610.3, 610.4): an engine return, or a
/// card's own row whose `filter` operand says so.
const fn until_return((program, filter): (bool, u16), routine: u16) -> bool {
    if program {
        return filter & delayed::ONE_SHOT != 0;
    }
    matches!(
        routine,
        UNTIL_RETURN | UNTIL_RETURN_HAND | UNTIL_PHASE_IN_TAPPED
    )
}

/// Whether a reflexive trigger of `source` already waits in the pending area.
/// Read only by the wrong branch of engine point `reflexive-once` (CR 603.12a).
#[cold]
fn reflexive_waiting<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> bool {
    let r = g.regions();
    r.pending.iter().enumerate().any(|(i, p)| {
        r.pending_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) == 0)
            && p.source == source
            && p.flags & gx_state::event::emit::pflag::REFLEXIVE != 0
    })
}

/// The delayed trigger's controller, `controller` unless an engine point is on:
/// the active player controls it (CR 603.7e); or the first seat does
/// (CR 603.7d, 603.3a). The turn plan is read only on the wrong branch.
#[inline(always)]
fn wrong_controller<G: EmitStore + ?Sized>(g: &mut G, controller: u8) -> u8 {
    if gx_state::mutant::on("delayed-controller-active") {
        return g.regions().turn_plan.active;
    }
    if gx_state::mutant::on("delayed-controller-wrong") {
        return 0;
    }
    controller
}
