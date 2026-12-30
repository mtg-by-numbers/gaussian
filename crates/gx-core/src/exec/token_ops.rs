//! `gx-core::exec` CREATE_EMBLEM, MANIFEST (CR 114, 701.40, 701.58, 701.62):
//! the tokens lane's family.
//!
//! `CREATE_EMBLEM #card, who` (CR 114.1, 114.2): a new object of the
//! emblem face `card` in the command zone, owned and controlled by seat `who`.
//! An emblem is not a token, so no token status is set and no state-based
//! action ceases it (CR 111.7 is about tokens); it is not a permanent, so it
//! never reaches the battlefield (CR 114.5).
//!
//! `MANIFEST dst, who, #kind`:
//! - `#0` manifest (CR 701.40a): the top card of seat `who`'s library onto the
//!   battlefield face down as a plain 2/2 creature (CR 708.2a), turned face
//!   down in the same batch as it enters (CR 708.3), known only to its
//!   controller (CR 708.5).
//! - `#1` cloak (CR 701.58a): the same with face-down profile
//!   `face_down::CLOAK` (a 2/2 creature with ward {2}).
//! - `#2` manifest dread (CR 701.62a, 701.62b): look at the top two cards of
//!   `who`'s library, choose one to manifest (plain 2/2), put the other into
//!   its owner's graveyard, then emit `Act(MANIFEST_DREAD)` even when some or
//!   all actions were impossible.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none; it runs only for these two ops.

use gx_prog::op::{Arg, Opcode};
use gx_state::event::emit::{act_kind, set_tail};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::free_scan;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::face_down;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, each, live};
use super::At;
use crate::control::choose::kind as choose_kind;

/// Manifest dread progress stored in [`Exec::aux`] across suspensions.
///
/// Layout (32 bits):
/// - bits `0..3`: phase (`START`, `CHOSEN`, `GRAVEYARD`, `NOTIFY`, `DONE`)
/// - bits `3..15`: unchosen (`other`) slot index (`NO_SLOT = 0x0FFF`)
/// - bits `15..27`: chosen slot index to follow into `a` (`NO_SLOT = 0x0FFF`)
/// - bits `27..32`: low 5 bits of `chosen`'s pre-move incarnation
mod dread {
    pub const START: u8 = 0;
    pub const CHOSEN: u8 = 1;
    pub const GRAVEYARD: u8 = 2;
    pub const NOTIFY: u8 = 3;
    pub const DONE: u8 = 4;
    pub const NO_SLOT: u16 = 0x0fff;
    const SLOT_MASK: u32 = 0x0fff;

    pub const fn pack(phase: u8, other: u16, chosen: u16, inc: u16) -> u32 {
        (phase as u32 & 0x7)
            | ((other as u32 & SLOT_MASK) << 3)
            | ((chosen as u32 & SLOT_MASK) << 15)
            | (((inc & 0x1f) as u32) << 27)
    }

    pub const fn phase(w: u32) -> u8 {
        (w & 0x7) as u8
    }

    pub const fn other(w: u32) -> u16 {
        ((w >> 3) & SLOT_MASK) as u16
    }

    pub const fn chosen(w: u32) -> u16 {
        ((w >> 15) & SLOT_MASK) as u16
    }

    pub const fn inc5(w: u32) -> u16 {
        (w >> 27) as u16
    }
}

impl Exec<'_> {
    /// Runs one of CREATE_EMBLEM, MANIFEST (CR 114, 701.40, 701.58, 701.62).
    pub(super) fn token_ops_step<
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
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, b, c] = ins.args;
        match op {
            Opcode::CreateEmblem => {
                let Some(who) = self.val(at.routine, b, pc, op)? else {
                    self.kill(a);
                    return Ok(());
                };
                let seat = Self::seat(g, who, pc, op)?;
                // Engine point (CR 114.2): the emblem goes to the next seat, not to
                // the player the effect names.
                let seat = if gx_state::mutant::on("emblem-to-next-seat") {
                    (usize::from(seat) + 1)
                        .checked_rem(g.regions().n)
                        .map_or(seat, |s| s as u8)
                } else {
                    seat
                };
                // CR 800.4a, 101.3: a seat that left the game creates no emblem.
                if each::left(g, seat) {
                    self.kill(a);
                    return Ok(());
                }
                let card = Self::imm(a);
                let emblem = self.stage_create(g, card, seat, (pc, false))?;
                // CR 607.2d: the emblem's ability reads the type that the ability which made it chose.
                match crate::chosen::handed_on(g, self.stack_obj, emblem) {
                    Some(ev) => self.stage(ev, pc),
                    None => Ok(()),
                }
            }
            Opcode::Manifest => {
                let kind = Self::imm(c);
                if kind > 2 {
                    return Err(ExecError::Unsupported(op));
                }
                let Some(who) = self.val(at.routine, b, pc, op)? else {
                    self.kill(a);
                    return Ok(());
                };
                // The high byte: another player's library, that seat plus one.
                let seat = Self::seat(g, who & 0xff, pc, op)?;
                let of = match who >> 8 {
                    0 => seat,
                    s => Self::seat(g, s - 1, pc, op)?,
                };
                match kind {
                    0 => {
                        self.manifest::<J, L, G>(g, d, log, a, (seat, of, face_down::MANIFEST), pc)
                    }
                    // Engine point `cloak-has-no-ward` (CR 701.58a).
                    1 if gx_state::mutant::on("cloak-has-no-ward") => {
                        self.manifest::<J, L, G>(g, d, log, a, (seat, of, face_down::MANIFEST), pc)
                    }
                    1 => self.manifest::<J, L, G>(g, d, log, a, (seat, of, face_down::CLOAK), pc),
                    _ => self.manifest_dread::<J, L, G, C>(g, d, log, chance, (a, seat), pc),
                }
            }
            _ => Err(ExecError::Unsupported(op)),
        }
    }

    /// Stages the creation of an emblem of face `card` for `seat` in the
    /// command zone (CR 114.1) and gives the object it will be. No free slot is a
    /// capacity refusal.
    pub(super) fn stage_create<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        card: u16,
        seat: u8,
        (pc, dungeon): (u16, bool),
    ) -> Result<u32, ExecError> {
        // CR 111.1, 114.1: in an open batch, slots staged by earlier creations
        // are still marked free in the store, so start past `create_floor`.
        let floor = if self.open { self.create_floor } else { 0 };
        let (slot, cmd) = {
            let r = g.regions();
            let slot = free_scan::first_set_from(r.free, floor, r.slots.len())
                .ok_or(ExecError::Slots(pc))?;
            // Engine point `dungeon-card-exiled` (CR 309.2b): wrong, a dungeon
            // card brought into the game is put into exile.
            let to = if dungeon && gx_state::mutant::on("dungeon-card-exiled") {
                zone::exile(r.n)
            } else {
                zone::command(r.n)
            };
            (slot, to)
        };
        let ev = Event::zone_move(
            0,
            slot as u32 | u32::from(card) << 16,
            pack_dest(cmd, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(seat) << 24);
        self.stage(ev, pc)?;
        if self.open {
            self.create_floor = slot + 1;
        }
        Ok(crate::act::entering::made_ref_of(g, &ev, slot))
    }

    /// `MANIFEST` `#0` / `#1` (CR 701.40a, 701.58a): the top card of the
    /// library of player `of` onto the battlefield face down with `profile`; register `a`
    /// holds it after. An empty library does nothing.
    fn manifest<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        a: Arg,
        (seat, of, profile): (u8, u8, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        // Resuming after a replacement suspension: follow the entered object
        // into `a` (CR 400.7) without manifesting a second card.
        if self.iter > 0 {
            let was = self.aux;
            self.aux = 0;
            self.iter = 0;
            if was != 0 {
                self.follow_manifest(g, a, was);
            }
            return Ok(());
        }
        let top = {
            let r = g.regions();
            let lib = (zone::library(of as usize), r.n);
            zone::cards(r.order, r.zones, r.index, r.slots, lib).next()
        };
        let Some(slot) = top else {
            self.kill(a);
            return Ok(());
        };
        let prev = if matches!(a, Arg::Reg(_)) {
            g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
                ObjRef {
                    slot,
                    incarnation: s.incarnation,
                }
                .to_u32()
            })
        } else {
            0
        };
        self.aux = prev;
        self.manifest_slot::<J, L, G>(
            g,
            d,
            log,
            a,
            (slot, profile, (of != seat).then_some(seat)),
            pc,
        )?;
        self.aux = 0;
        Ok(())
    }

    /// Puts `slot` onto the battlefield face down with `profile`, `under` a player who does not own it, in one batch
    /// and writes its new `ObjRef` to `a` (CR 701.40a, 701.58a, 708.3).
    /// Cards are manifested or cloaked one at a time (CR 701.40e, 701.58e),
    /// so inside an open batch it is refused, as manifest dread is.
    fn manifest_slot<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        a: Arg,
        (slot, profile, under): (u16, u8, Option<u8>),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let (obj, bf) = {
            let r = g.regions();
            let Some(s) = r.slots.get(usize::from(slot)) else {
                self.kill(a);
                return Ok(());
            };
            (
                ObjRef {
                    slot,
                    incarnation: s.incarnation,
                },
                zone::battlefield(r.n),
            )
        };
        // The card is the same object after the move, one incarnation on
        // (CR 400.7): the face-down row names that one.
        let after = ObjRef {
            slot: obj.slot,
            incarnation: zone::next_incarnation(obj.incarnation),
        };
        debug_assert!(live(g, obj.to_u32()).is_some());
        // CR 101.3, 111.12, 609.3: kill `a` before flushing so `self.set`
        // revives it only if the card actually enters the battlefield.
        self.kill(a);
        let ev = Event::zone_move(0, obj.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        // CR 701.40a: a card another player owns enters under the player who manifests it, whom the row names.
        // Engine point (CR 701.40a): wrong, it enters under its owner.
        let ev = match under.filter(|_| !gx_state::mutant::on("manifest-enters-under-its-owner")) {
            None => ev,
            Some(seat) => ev.with_c(pack_dest(bf, Pos::Bottom)).with_seat(seat),
        };
        self.stage(ev, pc)?;
        // Engine point (CR 701.40, 701.40a): wrong, the card enters face up.
        if !gx_state::mutant::on("manifest-enters-face-up") {
            self.stage(
                Event::new(K::TurnFaceDown, 0)
                    .with_a(after.to_u32())
                    .with_cause(profile),
                pc,
            )?;
        }
        if !matches!(a, Arg::Reg(_)) {
            return Ok(());
        }
        self.flush::<J, L, G>(g, d, log, pc)?;
        let now = {
            let r = g.regions();
            r.slots
                .get(usize::from(obj.slot))
                .filter(|s| s.zone == bf && s.incarnation != obj.incarnation)
                .map(|s| s.incarnation)
        };
        if let Some(incarnation) = now {
            self.set(
                a,
                ObjRef {
                    slot: obj.slot,
                    incarnation,
                }
                .to_u32(),
            );
        }
        Ok(())
    }

    /// Updates register `a` after a suspended manifest/cloak entry (CR 400.7,
    /// 609.3), reviving `a` only if the slot actually entered the battlefield.
    fn follow_manifest<G: EmitStore + ?Sized>(&mut self, g: &mut G, a: Arg, was: u32) {
        if was < super::super::SEAT_LIMIT {
            return;
        }
        let o = ObjRef::from_u32(was);
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        let now = r
            .slots
            .get(usize::from(o.slot))
            .filter(|s| s.zone == bf && s.incarnation != o.incarnation)
            .map(|s| s.incarnation);
        if let Some(incarnation) = now {
            self.set(
                a,
                ObjRef {
                    slot: o.slot,
                    incarnation,
                }
                .to_u32(),
            );
        }
    }

    /// `MANIFEST` `#2` — manifest dread (CR 701.62a, 701.62b): look at the top
    /// two cards of `seat`'s library, manifest one of them (plain 2/2), put
    /// the other into its owner's graveyard, then emit `Act(MANIFEST_DREAD)`
    /// even if some or all actions were impossible.
    fn manifest_dread<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        (a, seat): (Arg, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        self.iter = 0;
        match dread::phase(self.aux) {
            dread::START => self.dread_start::<J, L, G, C>(g, d, log, chance, (a, seat), pc),
            dread::CHOSEN => self.dread_chosen::<J, L, G, C>(g, d, log, chance, (a, seat), pc),
            dread::GRAVEYARD => {
                self.follow_dread(g, a);
                self.dread_graveyard::<J, L, G, C>(g, d, log, chance, seat, pc)?;
                self.dread_notify::<J, L, G>(g, d, log, seat, pc)
            }
            dread::NOTIFY => {
                self.follow_dread(g, a);
                self.dread_notify::<J, L, G>(g, d, log, seat, pc)
            }
            _ => {
                self.aux = 0;
                Ok(())
            }
        }
    }

    /// Updates register `a` after a suspended manifest-dread entry (CR 400.7,
    /// 609.3), using the chosen slot and pre-move incarnation packed in
    /// [`Exec::aux`]. Revives `a` only if the slot entered the battlefield.
    fn follow_dread<G: EmitStore + ?Sized>(&mut self, g: &mut G, a: Arg) {
        let slot = dread::chosen(self.aux);
        if slot == dread::NO_SLOT || !matches!(a, Arg::Reg(_)) {
            return;
        }
        let prev = dread::inc5(self.aux);
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        let now = r
            .slots
            .get(usize::from(slot))
            .filter(|s| s.zone == bf && (s.incarnation & 0x1f) != prev)
            .map(|s| s.incarnation);
        if let Some(incarnation) = now {
            self.set(a, ObjRef { slot, incarnation }.to_u32());
        }
    }

    /// The [`Exec::aux`] word while the card in slot `chosen` is manifested, with `other` looked at beside it.
    fn dread_word<G: EmitStore + ?Sized>(g: &mut G, other: u16, chosen: u16) -> u32 {
        let slot = g.regions().slots.get(usize::from(chosen));
        dread::pack(
            dread::GRAVEYARD,
            other,
            chosen,
            slot.map_or(0, |s| s.incarnation),
        )
    }

    /// Phase 0 of manifest dread: inspect top up to two cards.
    fn dread_start<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        (a, seat): (Arg, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (top, len) = Self::top2(g, seat);
        let [first, _] = top;
        if len == 0 {
            self.kill(a);
            // Engine point (CR 701.62b): wrong, with no card to look at, no
            // one has manifested dread.
            if gx_state::mutant::on("dread-empty-silent") {
                self.aux = 0;
                return Ok(());
            }
            self.aux = dread::pack(dread::NOTIFY, dread::NO_SLOT, dread::NO_SLOT, 0);
            return self.dread_notify::<J, L, G>(g, d, log, seat, pc);
        }
        self.look_at_slots::<J, L, G>(g, d, log, seat, top.get(..len).unwrap_or(&[]), pc)?;
        if len == 1 {
            self.aux = Self::dread_word(g, dread::NO_SLOT, first);
            self.manifest_slot::<J, L, G>(g, d, log, a, (first, face_down::MANIFEST, None), pc)?;
            if !matches!(a, Arg::Reg(_)) {
                self.flush::<J, L, G>(g, d, log, pc)?;
            }
            self.dread_graveyard::<J, L, G, C>(g, d, log, chance, seat, pc)?;
            return self.dread_notify::<J, L, G>(g, d, log, seat, pc);
        }
        let bad = ExecError::Operand {
            pc,
            op: Opcode::Manifest,
        };
        let tail = usize::from(self.sets.ok_or(bad)?);
        if g.regions()
            .frames
            .get(tail + set_tail::K)
            .is_none_or(|&k| k == 0)
        {
            return Err(bad);
        }
        self.aux = dread::pack(dread::CHOSEN, dread::NO_SLOT, dread::NO_SLOT, 0);
        self.iter = 0;
        Err(ExecError::Choose {
            pc,
            kind: choose_kind::LIBRARY,
            seat,
            min: 1,
            max: 1,
            reg: 0,
        })
    }

    /// Phase 1 of manifest dread: manifest the chosen card, then put the other
    /// into its owner's graveyard and notify.
    fn dread_chosen<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        (a, seat): (Arg, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let ([first, second], len) = Self::top2(g, seat);
        if len == 0 {
            self.kill(a);
            return self.dread_notify::<J, L, G>(g, d, log, seat, pc);
        }
        let pick_second = len == 2 && self.in_s0(g, second);
        let (chosen, other) = if len == 2 {
            if pick_second {
                (second, first)
            } else {
                (first, second)
            }
        } else {
            (first, dread::NO_SLOT)
        };
        self.aux = Self::dread_word(g, other, chosen);
        self.manifest_slot::<J, L, G>(g, d, log, a, (chosen, face_down::MANIFEST, None), pc)?;
        if !matches!(a, Arg::Reg(_)) {
            self.flush::<J, L, G>(g, d, log, pc)?;
        }
        self.dread_graveyard::<J, L, G, C>(g, d, log, chance, seat, pc)?;
        self.dread_notify::<J, L, G>(g, d, log, seat, pc)
    }

    /// Phase 2 of manifest dread: put the looked-at cards that were not
    /// manifested into their owner's graveyard at once (CR 701.62a). The
    /// chosen one is among them when it could not enter (CR 701.40f).
    fn dread_graveyard<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (other, chosen, inc) = (
            dread::other(self.aux),
            dread::chosen(self.aux),
            dread::inc5(self.aux),
        );
        // What it put there is what [`Exec::dread_notify`] names: both cards stay in the word.
        self.aux = dread::pack(
            dread::NOTIFY,
            dread::other(self.aux),
            dread::chosen(self.aux),
            dread::inc5(self.aux),
        );
        // Engine point (CR 701.62a): wrong, the other card stays in the library.
        let other = (!gx_state::mutant::on("dread-no-graveyard")).then_some(other);
        // Engine point (CR 701.62a, 701.40f): wrong, a chosen card that can't be manifested stays there.
        let chosen = (!gx_state::mutant::on("dread-refused-card-stays")).then_some(chosen);
        let library = zone::library(usize::from(seat));
        let mut goes = false;
        for (slot, still) in [(other, None), (chosen, Some(inc))] {
            let r = g.regions();
            let s = slot.and_then(|slot| r.slots.get(usize::from(slot)));
            let same = |i: u16| still.is_none_or(|was| i & 0x1f == was);
            if let (Some(slot), Some(s)) = (slot, s)
                && s.zone == library
                && same(s.incarnation)
            {
                let o = ObjRef {
                    slot,
                    incarnation: s.incarnation,
                };
                let to = pack_dest(zone::graveyard(usize::from(s.owner())), Pos::Top);
                self.stage(Event::zone_move(0, o.to_u32(), to, Cause::Effect), pc)?;
                goes = true;
            }
        }
        if !goes {
            return Ok(());
        }
        // A replacement that shuffles the milled card away draws from `chance` (CR 614.6, 701.24a).
        self.flush_via::<J, L, G, C>(g, d, log, chance, pc)
    }

    /// Phase 3 of manifest dread: stage and flush the completion event so
    /// "whenever a player manifests dread" triggers fire after the process
    /// completes (CR 701.62b), clearing `aux` on completion. It names the card
    /// put into the graveyard; two that went there are two rows of one batch,
    /// and with none the one row names nothing.
    fn dread_notify<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let yard = zone::graveyard(usize::from(seat));
        // Engine point (CR 701.62a, 603.2): wrong, the event does not say which card it was.
        let told = !gx_state::mutant::on("dread-names-no-card");
        let cards = [dread::other(self.aux), dread::chosen(self.aux)].map(|slot| {
            let s = g.regions().slots.get(usize::from(slot)).copied();
            s.filter(|s| told && s.zone == yard).map_or(0, |s| {
                ObjRef {
                    slot,
                    incarnation: s.incarnation,
                }
                .to_u32()
            })
        });
        self.aux = dread::pack(dread::DONE, dread::NO_SLOT, dread::NO_SLOT, 0);
        let did = Event::new(K::Act, 0)
            .with_seat(seat)
            .with_cause(act_kind::MANIFEST_DREAD);
        let [first, second] = cards;
        self.stage(did.with_a(if first == 0 { second } else { first }), pc)?;
        if first != 0 && second != 0 {
            self.stage(did.with_a(second), pc)?;
        }
        self.flush::<J, L, G>(g, d, log, pc)?;
        self.aux = 0;
        Ok(())
    }

    /// Emits `LookAt` for `seat` on each slot in `slots` and flushes.
    fn look_at_slots<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        seat: u8,
        slots: &[u16],
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        for &si in slots {
            let Some(inc) = g
                .regions()
                .slots
                .get(usize::from(si))
                .map(|s| s.incarnation)
            else {
                continue;
            };
            let o = ObjRef {
                slot: si,
                incarnation: inc,
            };
            self.stage(
                Event::new(K::LookAt, 0)
                    .with_a(o.to_u32())
                    .with_b(1 << seat),
                pc,
            )?;
        }
        self.flush::<J, L, G>(g, d, log, pc)
    }

    /// Top up to two slots of `seat`'s library.
    fn top2<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> ([u16; 2], usize) {
        let r = g.regions();
        let lib = (zone::library(usize::from(seat)), r.n);
        let mut out = [0u16; 2];
        let mut n = 0;
        for si in zone::cards(r.order, r.zones, r.index, r.slots, lib).take(2) {
            if let Some(dst) = out.get_mut(n) {
                *dst = si;
                n += 1;
            }
        }
        (out, n)
    }

    /// Whether `slot` is set in set register `s0`.
    fn in_s0<G: EmitStore + ?Sized>(&self, g: &mut G, slot: u16) -> bool {
        let Some(at) = self.sets else {
            return false;
        };
        let reg = usize::from(at) + set_tail::SETS;
        g.regions()
            .frames
            .get(reg + usize::from(slot) / 8)
            .is_some_and(|b| b & (1 << (slot % 8)) != 0)
    }
}
