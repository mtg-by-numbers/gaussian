//! `gx-core::exec` token, copy and face ops (11 "Algorithms", "Legality
//! checks on face events"): `CREATE_TOKEN`, `CREATE_TOKEN_COPY`,
//! `CREATE_TOKEN_COPY_TAPPED`, `TURN_FACE_UP` and `SET_FACE`. A refused face
//! change emits nothing.
//!
//! Cost: these ops run only when a routine names them; a game without
//! tokens or faces never enters this module.

use crate::control::cast::noted;
use crate::marks::link::{ACT_TALLY_OF, LINK_ORIGIN};
use crate::trigger::repl_reflex::card_operand;
use gx_prog::copy::{SAME_FACES, SAME_FACES_BACK, SINGLE_FACED};
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::emit::patch::{PatchBody, patch_body_to_words, patch_row};
use gx_state::event::emit::pile::{comp_card, pile_comp};
use gx_state::event::emit::{CREATE_PATCH, CREATE_TOKEN, PATCH_WORDS, enter_face};
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::free_scan;
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, copy_val};
use gx_view::derive::{Buffer, Source};

pub(crate) mod door;
pub(crate) mod mark;
mod size;
pub(crate) mod turn;
use super::copy_original::CopyOriginal;
use super::{Exec, ExecError, Routine, derive_err, live, live_existing};
use size::token_size;

/// Card types that cannot enter the battlefield face up or be turned to by a
/// face change (CR 304.4, 307.4, 400.4a, 701.27e, 701.28e, 701.40g):
/// instant (02-signature bit 6) and sorcery (bit 13; the mask once named
/// phenomenon's bit 9 by mistake).
pub(crate) const SPELL_TYPES: u16 = (1 << 6) | (1 << 13);

/// The copy value `v` a token is made with; engine points: wrong, its face or its patch is dropped.
#[inline(always)]
fn copied_mutants(v: u32) -> u32 {
    let (card, face, patch) = (copy_val::card(v), copy_val::face(v), copy_val::patch(v));
    if gx_state::mutant::on("token-copy-face-dropped") {
        copy_val::pack(card, 0, patch)
    } else if gx_state::mutant::on("token-size-not-copied") {
        copy_val::pack(card, face, 0)
    } else {
        v
    }
}

/// The card a `CREATE_TOKEN` makes its token of (CR 111.3).
#[inline(always)]
fn face_of(card: u16) -> u16 {
    // Engine point (CR 111.3): wrong, the token is made with no face, so it
    // has none of the characteristics its effect defines.
    if gx_state::mutant::on("token-face-unset") {
        0
    } else {
        card
    }
}

/// Bit 31 of [`Exec::aux`] while `COPY_STACK_OBJECT` waits in a `Replace`
/// frame: set when the copied spell had targets so [`Exec::restart_copy`]
/// asks for new targets (CR 707.10c). Low bits hold `slot + 1` (0 is none;
/// slots fit `u16`).
pub(super) const COPY_HAS_TARGETS: u32 = 1 << 31;

/// Beside it from this bit on, three bits: how many seats after the copy's controller the original's sits.
const COPY_SHIFT_AT: u32 = 24;

/// [`Exec::aux`] while `CHANGE_TARGETS` waits for the `Cast` frame that poses
/// the new targets: the run comes back to the same op, which then goes on.
const CHANGE_ASKED: u32 = 1 << 30;

impl Exec<'_> {
    /// Runs `CREATE_TOKEN` or `CREATE_TOKEN_SIZED` (CR 111.3, 208.2, 608.2h).
    fn create_token_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let (dst, size) = if op == Opcode::CreateTokenSized {
            let imm = Self::imm(a);
            let (dst, size) = (gx_prog::copy::sized_dst(imm), gx_prog::copy::sized_reg(imm));
            let tough = gx_prog::copy::sized_toughness_reg(imm).map(Arg::Reg);
            (Arg::Reg(dst), Some((Arg::Reg(size), tough)))
        } else {
            (a, None)
        };
        let Some(card) = self.val(routine, card_operand(b), pc, op)? else {
            self.kill(dst);
            return Ok(());
        };
        let Some(who) = self.val(routine, c, pc, op)? else {
            self.kill(dst);
            return Ok(());
        };
        let seat = Self::seat(g, who, pc, op)?;
        let card = face_of(u16::try_from(card).map_err(|_| bad)?);
        // CR 111.3, 608.2h: the size is read once, here, before the token exists; a count that
        // moves later does not move it. CR 208.2: toughness has a register of its own when the
        // two numbers differ.
        let size = match size {
            Some((r, tough)) => {
                let p = self.val(routine, r, pc, op)?;
                let t = match tough {
                    Some(t) => self.val(routine, t, pc, op)?,
                    None => p,
                };
                let Some((p, t)) = p.zip(t) else {
                    self.kill(dst);
                    return Ok(());
                };
                Some(token_size(g, (p, t), seat))
            }
            None => None,
        };
        if !self.open {
            self.arrival_no_abilities = self.arrival_removes_abilities(g, routine);
        }
        // CR 111.3, 614.1d: the making effect's "tapped"; the event carries it, so a copy of the
        // token does not (707.2).
        let tapped = self.work.derive.prog.entry(card, 0).made_tapped;
        self.create_token::<J, L, G>(
            g,
            d,
            log,
            dst,
            (copy_val::pack(card, 0, 0), seat, tapped, size, false),
            pc,
        )
    }

    /// Runs one op of this module.
    pub(super) fn face_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let [a, b, c] = ins.args;
        match op {
            Opcode::CreateToken | Opcode::CreateTokenSized => {
                self.create_token_step::<J, L, G>(g, d, log, routine, ins, pc)
            }
            Opcode::CreateTokenCopy
            | Opcode::CreateTokenCopyTapped
            | Opcode::CreateTokenCopyExcept => {
                self.create_token_copy::<J, L, G>(g, d, log, routine, ins, pc)
            }
            Opcode::CopyStackObject => self.copy_stack::<J, L, G>(g, d, log, routine, ins, pc),
            Opcode::ChangeTargets | Opcode::MustChangeTarget => {
                self.change_targets(g, routine, ins, pc)
            }
            Opcode::TurnFaceUp => {
                let Some(si) = self
                    .val(routine, a, pc, op)?
                    .and_then(|v| live_existing(g, v))
                else {
                    return Ok(());
                };
                self.turn_face_up(g, si, pc)
            }
            Opcode::SetFace => {
                let probe = gx_prog::op::face_can::dest(Self::imm(c));
                let Some(si) = self
                    .val(routine, a, pc, op)?
                    .and_then(|v| live_existing(g, v))
                else {
                    if let Some(dst) = probe {
                        self.set(Arg::Reg(dst), 0);
                    }
                    return Ok(());
                };
                // 02 `SET_FACE`: `b` the face-change code, `c` a door's face (F12) or a
                // `face_can` probe. What the permanent copies is read, also when nothing has
                // read it since a load.
                let derive = &mut self.work.derive;
                derive
                    .pull(&*g, d, gx_view::derive::ViewId::Chars)
                    .map_err(derive_err(pc))?;
                self.set_face(g, d, si, (b, c), pc)
            }
            _ => Err(ExecError::Unsupported(op)),
        }
    }

    /// `CREATE_TOKEN_COPY dst, src, who` and `CREATE_TOKEN_COPY_TAPPED dst, src, who`
    /// (11; CR 111.1, 111.12, 608.2h, 614.1d, 707.2, 707.2b): a token copy of
    /// `src` under `who` (tapped without a `Tap` event for the tapped op),
    /// carrying `src`'s full `CopyVal` (card, face and patch byte unchanged)
    /// from `chars` when live or from held LKI once it has left its zone.
    fn create_token_copy<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let [a, b, c] = ins.args;
        let (a, tapped, template) = if op == Opcode::CreateTokenCopyExcept {
            let imm = Self::imm(a);
            (
                Arg::Reg(gx_prog::copy::op_reg(imm)),
                gx_prog::copy::op_tapped(imm),
                gx_prog::copy::op_template(imm),
            )
        } else {
            (a, op == Opcode::CreateTokenCopyTapped, 0)
        };
        let Some(src) = self.val(routine, b, pc, op)? else {
            self.kill(a);
            return Ok(());
        };
        let (template, embalmed) = embalm_template(self.work.derive.prog, template);
        let (v, mark) = if let Some(si) = self.here(g, src) {
            self.work
                .derive
                .pull(&*g, d, gx_view::derive::ViewId::Chars)
                .map_err(derive_err(pc))?;
            let view = d.view();
            let e = gx_view::chars::get(&view, si).ok_or(ExecError::Operand { pc, op })?;
            let prog = self.work.derive.prog;
            let made = mark::face_mark(prog, g.regions().patches, &e);
            (copied_mutants(door::copy(prog, e.copy)), made)
        } else if let Some(e) = crate::act::held_lki(g, self.group, src) {
            let prog = self.work.derive.prog;
            let made = mark::face_mark(prog, g.regions().patches, &e);
            (door::copy(prog, e.copy), made)
        } else if gx_state::mutant::on("gone-token-copy-made") {
            // Engine point (CR 111.12): wrong, a copy of an object that no
            // longer exists is made from the card its slot last held.
            let r = g.regions();
            let slot = usize::from(ObjRef::from_u32(src).slot);
            (
                copy_val::pack(r.slots.get(slot).map_or(0, |s| s.card), 0, 0),
                0,
            )
        } else {
            self.kill(a);
            return Ok(());
        };
        // Engine point (CR 110.5a): wrong, a token copy takes its original's
        // tapped status.
        let tapped = tapped
            || gx_state::mutant::on("copy-keeps-status")
                && live(g, src)
                    .and_then(|si| g.regions().slots.get(si).map(|s| s.status))
                    .is_some_and(|st| st & gx_state::zone::status::TAPPED != 0);
        let Some(who) = self.val(routine, c, pc, op)? else {
            self.kill(a);
            return Ok(());
        };
        let seat = Self::seat(g, who, pc, op)?;
        // CR 800.4a, 101.3: a seat that left the game creates no stack copy.
        if super::each::left(g, seat) {
            self.kill(a);
            return Ok(());
        }
        let (card, face) = (copy_val::card(v), copy_val::face(v));
        if self.spell_face(card, face) {
            self.kill(a);
            return Ok(());
        }
        if crate::act::entering::own::entries_clash(self.work.derive.prog, g.regions().patches, v) {
            return Err(ExecError::Staging(pc));
        }
        let v = self.layer_copy_templates(g, v, [template, mark], pc)?;
        if !self.open {
            self.arrival_no_abilities = self.arrival_removes_abilities(g, routine);
        }
        self.create_token::<J, L, G>(g, d, log, a, (v, seat, tapped, None, embalmed), pc)
    }

    /// Stages each copy-exception template over `v` in turn (CR 707.9b).
    fn layer_copy_templates<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        v: u32,
        templates: [u16; 2],
        pc: u16,
    ) -> Result<u32, ExecError> {
        let (card, face) = (copy_val::card(v), copy_val::face(v));
        let mut v = v;
        for template in templates {
            if template == 0 {
                continue;
            }
            let body = PatchBody {
                parent: copy_val::patch(v),
                template,
                size: None,
            };
            let patch = self.stage_patch(g, &body, pc)?;
            v = copy_val::pack(card, face, patch);
        }
        Ok(v)
    }

    /// Reuses an identical staged `PatchAdd` in this batch, or (nothing staged
    /// that could free it) a live pool row with the same content, or stages a
    /// new one (CR 707.9b, 111.3). A patch is a value: its holders only count.
    pub(super) fn stage_patch<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        body: &PatchBody,
        pc: u16,
    ) -> Result<u8, ExecError> {
        let mut want = [0u16; PATCH_WORDS];
        if !patch_body_to_words(body, &mut want) {
            return Err(ExecError::Staging(pc));
        }
        let mut used = [0u32; 4];
        for ev in self.work.staged.get(..self.staged).unwrap_or(&[]) {
            if ev.event_kind() != Some(K::PatchAdd) || ev.c() == 0 {
                continue;
            }
            let id = ev.c() as u8;
            if let Some(w) = used.get_mut(usize::from(id - 1) / 32) {
                *w |= 1 << (usize::from(id - 1) % 32);
            }
            if self
                .work
                .payload
                .get(ev.a as usize..ev.a as usize + PATCH_WORDS)
                == Some(&want[..])
            {
                return Ok(id);
            }
        }
        if self.staged == 0
            && let Some(id) = live_patch(g, body)
        {
            return Ok(id);
        }
        let id = free_patch_id(g, &used).ok_or(ExecError::Staging(pc))?;
        let off = self.payload;
        let dst = self
            .work
            .payload
            .get_mut(off..off + PATCH_WORDS)
            .ok_or(ExecError::Staging(pc))?;
        dst.copy_from_slice(&want);
        self.payload += PATCH_WORDS;
        self.stage(
            Event::new(K::PatchAdd, 0)
                .with_a(off as u32)
                .with_b(patch_row(body))
                .with_c(u32::from(id)),
            pc,
        )?;
        Ok(id)
    }

    /// Stages what the copy `new` of `orig` does not have of it (CR 707.10): a choice that its original was made
    /// without (CR 607.5a), and what was so as the original was cast, for the copy was not.
    fn stage_not_had<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        orig: &CopyOriginal,
        new: ObjRef,
        pc: u16,
    ) -> Result<(), ExecError> {
        let made = crate::chosen::made(&crate::chosen::choices(&g.regions()), orig.obj.to_u32());
        if let Some(effect) = made {
            self.stage(crate::chosen::unlinked_row(new.to_u32(), effect, 0), pc)?;
        }
        let Some((card, face, 0)) = orig.face(g) else {
            return Ok(());
        };
        let paid = orig.options(g);
        match noted::uncast(self.work.derive.prog, (card, face), paid, new) {
            Some(ev) => self.stage(ev, pc),
            None => Ok(()),
        }
    }

    /// `COPY_STACK_OBJECT dst, src, who` (CR 707.10): a copy of stack
    /// object `src` on top of the stack, controlled by seat `who`; `dst`
    /// holds it after. With a target, its controller may choose new
    /// targets (707.10c): [`ExecError::Cast`]
    /// with `NEW_TARGETS` asks the `Resolve` frame for a `Cast` frame at
    /// 601.2c. If `CopyStack` suspends in a `Replace` frame, `aux` carries
    /// `(slot + 1)` and [`COPY_HAS_TARGETS`] into [`Self::restart_copy`];
    /// after the `Cast` frame pops, `aux` is 0 so `restart` finishes the op.
    pub(super) fn copy_stack<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let [a, b, c] = ins.args;
        self.need_flush(pc)?;
        let (a, retarget, template) = if op == Opcode::CopyStackObjectExcept {
            let imm = Self::imm(a);
            (
                Arg::Reg(gx_prog::copy::op_reg(imm)),
                gx_prog::copy::op_tapped(imm),
                gx_prog::copy::op_template(imm),
            )
        } else {
            (a, op == Opcode::CopyStackObject, 0)
        };
        let to = matches!(op, Opcode::CopyStackObjectTo | Opcode::CopyStackObjectFor);
        // CR 707.10d, 707.10e: the copy of `TO` waits for its target's legality.
        if to && !self.copy_legal(routine, ins, pc)? {
            return Ok(());
        }
        // CR 707.10: only a stack object, or a spell that left it with an
        // image held (608.2h), is copied; else the routine goes on.
        let raw = self.val(routine, b, pc, op)?;
        let Some(orig) = self.copy_original(g, raw) else {
            self.kill(a);
            return Ok(());
        };
        let Some(who) = self.val(routine, Self::copy_seat(ins), pc, op)? else {
            self.kill(a);
            return Ok(());
        };
        let seat = Self::seat(g, who, pc, op)?;
        // CR 800.4a, 101.3: a seat that left the game creates no stack copy.
        if super::each::left(g, seat) {
            self.kill(a);
            return Ok(());
        }
        let (slot, inc) = {
            let r = g.regions();
            let slot =
                free_scan::first_set_from(r.free, 0, r.slots.len()).ok_or(ExecError::Slots(pc))?;
            (slot, r.slots.get(slot).map_or(0, |s| s.incarnation))
        };
        let o = ObjRef {
            slot: slot as u16,
            incarnation: inc,
        };
        let ev = Event::new(K::CopyStack, 0)
            .with_a(o.to_u32())
            .with_b(orig.obj.to_u32())
            .with_seat(seat);
        let patch = self.exception_patch(g, &orig, template, pc)?;
        if orig.misread(patch) {
            self.kill(a);
            return Ok(());
        }
        self.stage(orig.held(ev, patch), pc)?;
        // On the stack the copy is a new object of its slot (CR 400.7).
        let new = ObjRef {
            incarnation: zone::next_incarnation(o.incarnation),
            ..o
        };
        self.stage_not_had(g, &orig, new, pc)?;
        self.stage_same_ability(g, new.to_u32(), orig.obj.to_u32(), pc)?;
        self.stage_paid_objects(g, o, orig.obj, pc)?;
        if orig.spliced(g) {
            self.stage_spliced(g, o, orig.obj, pc)?;
        }
        if to {
            self.stage_copy_target(g, routine, (c, o, &orig), pc)?;
        }
        // Remember the slot and whether the original had targets across a
        // `Replace` suspension (CR 707.10, 707.10c, 616.1).
        // `COPY_STACK_OBJECT_SAME` keeps the original's targets and asks nothing.
        let ask = orig.targets && (retarget || gx_state::mutant::on("copy-same-targets-asks"));
        // CR 707.10: what the copy keeps stays with the player it was chosen for (`cast::places`).
        let shift = if ask { orig.seats_after(g, seat) } else { 0 };
        self.aux = (u32::from(o.slot) + 1)
            | if ask { COPY_HAS_TARGETS } else { 0 }
            | u32::from(shift) << COPY_SHIFT_AT;
        self.flush::<J, L, G>(g, d, log, pc)?;
        self.aux = 0;
        // Engine point (CR 707.10): the copy is counted as cast.
        if gx_state::mutant::on("copy-spell-counts-as-cast") {
            self.count_as_cast::<J, L, G>(g, d, log, o.slot, pc)?;
        }
        self.finish_copy(g, a, o.slot, (ask, shift), pc)
    }

    /// Says of `new`, the copy of the ability `orig`, that it is the same one: of the same card (CR 707.10,
    /// 607.5), and with the same count of activations (CR 113.2c).
    fn stage_same_ability<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        new: u32,
        orig: u32,
        pc: u16,
    ) -> Result<(), ExecError> {
        if gx_state::mutant::on("copied-ability-forgets-its-origin") {
            return Ok(());
        }
        let origin = crate::marks::origin(&g.regions(), orig, LINK_ORIGIN);
        self.stage_origin(new, (LINK_ORIGIN, origin), pc)?;
        let count = crate::marks::link_value(g, orig, ACT_TALLY_OF);
        if count == 0 {
            return Ok(());
        }
        let ev = Event::new(K::LinkSet, 0)
            .with_a(new)
            .with_b(u32::from(ACT_TALLY_OF) | u32::from(count) << 16);
        self.stage(ev, pc)
    }

    /// The wrong engine of `copy-spell-counts-as-cast`: the copy in `slot`
    /// is committed as a cast spell (CR 601.2i, 707.10).
    #[cold]
    #[inline(never)]
    fn count_as_cast<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        slot: u16,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let Some(incarnation) = g
            .regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
        else {
            return Ok(());
        };
        let now = ObjRef { slot, incarnation };
        self.stage(Event::new(K::CastCommitted, 0).with_a(now.to_u32()), pc)?;
        self.flush::<J, L, G>(g, d, log, pc)
    }

    /// `CHANGE_TARGETS spell` (CR 115.7a): the resolving ability's controller
    /// changes the targets of stack object `spell`. [`ExecError::Cast`] with
    /// `NEW_TARGETS` asks the `Resolve` frame for the 601.2c target decisions
    /// over the spell's own run, so only objects that meet its restrictions
    /// are offered (a target left illegal is rolled back to the old one). A
    /// spell that is gone, off the stack or has no target is left alone.
    fn change_targets<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        self.need_flush(pc)?;
        // Engine point (CR 115.7a): the effect changes nothing.
        if gx_state::mutant::on("change-targets-ignored") {
            return Ok(());
        }
        if self.aux == CHANGE_ASKED {
            self.aux = 0;
            return Ok(());
        }
        let v = self
            .val(routine, ins.args[0], pc, op)?
            .and_then(|v| live(g, v));
        let Some(si) = v else {
            return Ok(());
        };
        let r = g.regions();
        let Some(s) = r.slots.get(si).filter(|s| s.zone == zone::stack(r.n)) else {
            return Ok(());
        };
        if s.targets_at == 0 {
            return Ok(());
        }
        let card = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        };
        self.aux = CHANGE_ASKED;
        Err(ExecError::Cast {
            pc,
            card: card.to_u32(),
            flags: super::cast_flag::NEW_TARGETS,
            face: 0,
            mode: if op == Opcode::MustChangeTarget {
                super::cast_flag::MUST_CHANGE
            } else {
                0
            },
        })
    }

    /// Marks register `dst` dead (CR 101.3, 111.12, 609.3: an op that reads it
    /// skips).
    pub(super) fn kill(&mut self, dst: Arg) {
        if let Arg::Reg(r) = dst {
            self.regs.dead |= 1 << r;
        }
    }

    /// Finishes a creation or stack copy after its batch ran: sets register
    /// `a` to `slot`'s current `ObjRef` when occupied, and requests
    /// `NEW_TARGETS` when `tgts` is set (CR 707.10, 707.10c). No token or copy
    /// made: `a` is dead (CR 101.3, 111.12, 609.3: an op that reads it skips);
    /// a replaced-away creation or copy leaves `slot` free and skips
    /// `NEW_TARGETS`.
    fn finish_copy<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        a: Arg,
        slot: u16,
        (tgts, shift): (bool, u8),
        pc: u16,
    ) -> Result<(), ExecError> {
        let now = {
            let r = g.regions();
            let i = usize::from(slot);
            r.slots
                .get(i)
                .filter(|_| !zone::bit(r.free, i))
                .map(|s| s.incarnation)
        };
        let Some(incarnation) = now else {
            self.kill(a);
            return Ok(());
        };
        let new = ObjRef { slot, incarnation };
        if let Arg::Reg(_) = a {
            self.set(a, new.to_u32());
        }
        // Engine point (CR 707.10c): the copy keeps its targets, asks nothing.
        if tgts && !gx_state::mutant::on("copy-spell-keeps-targets") {
            return Err(ExecError::Cast {
                pc,
                card: new.to_u32(),
                flags: super::cast_flag::NEW_TARGETS,
                face: shift,
                mode: 1,
            });
        }
        Ok(())
    }

    /// Resumes `CREATE_TOKEN`, `CREATE_TOKEN_COPY`, `CREATE_TOKEN_COPY_TAPPED`,
    /// or `COPY_STACK_OBJECT` after its batch waited in a `Replace` frame
    /// (CR 111.1, 400.7, 707.10, 707.10c, 616.1).
    pub(super) fn restart_copy<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        a: Arg,
        pc: u16,
    ) -> Result<Option<u32>, ExecError> {
        let raw = self.aux;
        self.aux = 0;
        let Some(slot) = (raw & 0xFFFF).checked_sub(1) else {
            return Ok(None);
        };
        let tgts = raw & COPY_HAS_TARGETS != 0 && self.iter == 1;
        let shift = (raw >> COPY_SHIFT_AT) as u8 & 7;
        self.finish_copy(g, a, slot as u16, (tgts, shift), pc)
            .map(|()| None)
    }

    /// The `SET_FACE` turn-up probe: sets register `dst` to 1 when slot `si` is a face-down
    /// permanent on the battlefield whose card is not an instant or sorcery (CR 701.40g,
    /// 701.58g, 708.8); a spell card is revealed and left face down (CR 701.58g). With `card`,
    /// the register instead says whether the printed card, its front face, is a creature card:
    /// no effect on the permanent counts (CR 701.20a, 708.2a), and a token is no card.
    pub(super) fn turn_up_probe<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        si: usize,
        (dst, card): (u8, bool),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (n, slot, pile) = {
            let (r, (piles, _)) = g.regions_piles();
            let Some(s) = r.slots.get(si).copied() else {
                self.set(Arg::Reg(dst), 0);
                return Ok(());
            };
            let pile = (s.pile.checked_sub(1)).and_then(|p| piles.get(usize::from(p)).copied());
            (r.n, s, pile)
        };
        let down = slot.zone == zone::battlefield(n) && slot.status & status::FACE_DOWN != 0;
        if !down {
            self.set(Arg::Reg(dst), 0);
            return Ok(());
        }
        if card {
            let creature = crate::control::combat::ty::CREATURE;
            let is = slot.status & status::TOKEN == 0
                && self.prog_face(slot.card, 0).types & creature != 0;
            self.set(Arg::Reg(dst), u32::from(is));
            return Ok(());
        }
        let face = if slot.status & (status::TOKEN | status::COPY | status::FLIPPED) == 0 {
            0
        } else {
            slot.face
        };
        let parts = (pile.iter()).flat_map(|p| (1..usize::from(p.len)).map(|i| pile_comp(p, i)));
        if self.spell_down(slot.card, face, parts) {
            let o = ObjRef {
                slot: si as u16,
                incarnation: slot.incarnation,
            };
            let all = (1u32 << n) - 1;
            self.stage(Event::new(K::Reveal, 0).with_a(o.to_u32()).with_b(all), pc)?;
            self.set(Arg::Reg(dst), 0);
            return Ok(());
        }
        // CR 101.2, 701.40g: nor does what an effect keeps from being turned face up.
        let up = Event::new(K::TurnFaceUp, 0).with_a(
            ObjRef {
                slot: si as u16,
                incarnation: slot.incarnation,
            }
            .to_u32(),
        );
        let can = gx_state::mutant::on("turn-up-effect-ignores-cant") || !self.barred(g, d, &up);
        self.set(Arg::Reg(dst), u32::from(can));
        Ok(())
    }

    /// Whether the face-down permanent `card`/`face`, with merged parts `parts`, is
    /// represented by an instant or sorcery card (CR 701.40g, 701.58g, 731.2g).
    fn spell_down<I: Iterator<Item = u32>>(&self, card: u16, face: u8, parts: I) -> bool {
        // Engine point (CR 701.40g, 701.58g): wrong, an instant or sorcery
        // card turns face up.
        let spell = self.prog_face(card, face).types & SPELL_TYPES != 0
            || parts
                .into_iter()
                .any(|c| self.prog_face(comp_card(c), 0).types & SPELL_TYPES != 0);
        spell && !gx_state::mutant::on("spell-turns-face-up")
    }

    /// Turns face-down battlefield permanent `si` face up (CR 708.8), or if
    /// its revealed face is an instant or sorcery card, reveals it to all
    /// players and leaves it face down without emitting `TurnFaceUp`
    /// (CR 701.40g, 701.58g).
    fn turn_face_up<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        si: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (n, slot, pile) = {
            let (r, (piles, _)) = g.regions_piles();
            let Some(s) = r.slots.get(si).copied() else {
                return Ok(());
            };
            let pile = (s.pile.checked_sub(1)).and_then(|p| piles.get(usize::from(p)).copied());
            (r.n, s, pile)
        };
        if slot.status & status::FACE_DOWN == 0 || slot.zone != zone::battlefield(n) {
            return Ok(());
        }
        let o = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        };
        let face = if slot.status & (status::TOKEN | status::COPY | status::FLIPPED) == 0 {
            0
        } else {
            slot.face
        };
        // CR 731.2g: nor does a merged permanent with such a card under its top.
        let parts = (pile.iter()).flat_map(|p| (1..usize::from(p.len)).map(|i| pile_comp(p, i)));
        if self.spell_down(slot.card, face, parts) {
            let all = (1u32 << n) - 1;
            return self.stage(Event::new(K::Reveal, 0).with_a(o.to_u32()).with_b(all), pc);
        }
        // CR 116.2b, 608.2c: the player whose special action or effect it is turns it face up. Engine point: its owner.
        let by = (self.ctx.slots.get(Ctx::Controller as usize)).map_or(SEAT_NONE, |&c| c as u8);
        let owners = gx_state::mutant::on("turned-up-by-its-owner");
        let by = if owners { slot.owner() } else { by };
        self.stage(
            Event::new(K::TurnFaceUp, 0)
                .with_a(o.to_u32())
                .with_seat(by),
            pc,
        )
    }

    pub(super) fn prog_face(&self, card: u16, face: u8) -> Face {
        self.work.derive.prog.face(card, face)
    }

    /// Whether `card`'s `face` is an instant or sorcery, which no token is
    /// made of (CR 111.5, 304.4, 307.4).
    fn spell_face(&self, card: u16, face: u8) -> bool {
        // Engine point (CR 111.5): wrong, a token of an instant or sorcery is made.
        self.prog_face(card, face).types & SPELL_TYPES != 0
            && !gx_state::mutant::on("spell-token-created")
    }

    /// Marks the token made in slot `slot` as made by its own embalm (CR 702.128a) as
    /// it enters, in the same batch as its creation.
    fn stage_embalm_mark(&mut self, slot: u16, inc: u16, pc: u16) -> Result<(), ExecError> {
        let target = ObjRef {
            slot,
            incarnation: zone::next_incarnation(inc),
        };
        let row = Event::new(K::Designate, 0)
            .with_a(target.to_u32())
            .with_c(u32::from(gx_state::facts::id::EMBALMED));
        self.stage(row, pc)
    }

    /// A token with copiable values `v` (its card, face and patch; 11; CR 111.1,
    /// 111.4, 707.2), owned and controlled by `seat` (111.2), onto the
    /// battlefield (tapped with no `Tap` event when `tapped` is set, CR 614.1d);
    /// register `a` holds it after (400.7). No token made: `a` is dead (608.2b:
    /// an op that reads it skips). No free slot is a capacity refusal.
    fn create_token<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        a: Arg,
        (v, seat, tapped, size, embalmed): (u32, u8, bool, Option<(i16, i16)>, bool),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let card = copy_val::card(v);
        let face = copy_val::face(v);
        // CR 111.5, 304.4, 307.4: an instant or sorcery can't enter the
        // battlefield, so a token copy of one is not created.
        if self.spell_face(card, face) {
            self.kill(a);
            return Ok(());
        }
        // CR 800.4b, 800.4d: a token that would be created under the control
        // of (and owned by) a player who has left the game is not created.
        if super::each::left(g, seat) {
            self.kill(a);
            return Ok(());
        }
        // CR 111.1: each token is a new object. In an open batch the
        // slots its earlier creations staged are still free in the store,
        // so the search starts past them (`create_floor`).
        let floor = if self.open { self.create_floor } else { 0 };
        let (slot, inc, bf) = {
            let r = g.regions();
            let slot = free_scan::first_set_from(r.free, floor, r.slots.len())
                .ok_or(ExecError::Slots(pc))?;
            let inc = r.slots.get(slot).map_or(0, |s| s.incarnation);
            (slot, inc, zone::battlefield(r.n))
        };
        // CR 111.3, 707.2: a size set by the effect is a copiable value; it
        // rides in a patch the token holds (a copy of it names the same one).
        let patch = match size {
            Some(_) => {
                let body = PatchBody {
                    parent: copy_val::patch(v),
                    template: 0,
                    size,
                };
                self.stage_patch(g, &body, pc)?
            }
            None => copy_val::patch(v),
        };
        let top = if patch != 0 { patch } else { seat };
        let flags = CREATE_TOKEN
            | if tapped { enter_face::CREATE_TAPPED } else { 0 }
            | if patch != 0 { CREATE_PATCH } else { 0 };
        let mut ev = Event::zone_move(
            0,
            slot as u32 | u32::from(card) << 16,
            pack_dest(bf, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(face) << 16 | u32::from(top) << 24)
        .with_flags(flags);
        if patch != 0 {
            ev = ev.with_seat(seat);
        }
        self.kill(a);
        self.stage(ev, pc)?;
        if embalmed {
            self.stage_embalm_mark(slot as u16, inc, pc)?;
        }
        if self.open {
            self.create_floor = slot + 1;
        }
        let o = ObjRef {
            slot: slot as u16,
            incarnation: inc,
        };
        // A creation that waits on a replacement choice names its slot in
        // `aux` as `slot + 1` (0 is none), so the restart can leave the
        // token in register `a` whatever the slot's incarnation.
        // Slots fit u16, so `slot + 1` fits the u32 word.
        self.aux = u32::from(o.slot) + 1;
        self.moved::<J, L, G>(g, d, log, a, o, pc)?;
        // The creation did not suspend (an `Err` above leaves `aux` for the
        // restart): the slot is consumed, so a later op that keeps its own
        // state in `aux` (`SCRY`, `SURVEIL`) starts clean.
        self.aux = 0;
        Ok(())
    }
}

/// The template to apply and whether it is the card's own embalm (CR 702.128a): an
/// embalm template enters its token marked as embalmed, unless the engine point drops it.
fn embalm_template(prog: &dyn gx_view::ce::part::Program, template: u16) -> (u16, bool) {
    let embalmed = template != 0 && prog.copy_except(template).embalmed;
    if embalmed && gx_state::mutant::on("embalm-exceptions-dropped") {
        (0, false)
    } else {
        (template, embalmed)
    }
}

/// A live patch row holding exactly `body`, with room for more holders.
#[cold]
#[inline(never)]
fn live_patch<G: EmitStore + ?Sized>(g: &mut G, body: &PatchBody) -> Option<u8> {
    let (parent, template) = (body.parent, body.template);
    // A mark has no size and is reused like a sized patch: one row serves every
    // token of a chain that has it.
    let (flags, p, t) = match body.size {
        Some((p, t)) => (1, p, t),
        None if matches!(template, SINGLE_FACED | SAME_FACES | SAME_FACES_BACK) => (0, 0, 0),
        None => return None,
    };
    let r = g.regions();
    r.patches
        .iter()
        .enumerate()
        .find(|&(i, row)| {
            r.patches_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) == 0)
                && row.refs < 128
                && (row.parent, row.template, row.flags) == (parent, template, flags)
                && (row.power, row.toughness) == (p, t)
        })
        .and_then(|(i, _)| u8::try_from(i + 1).ok())
}

/// Lowest free 1-based patch id in `g.patches_free` not set in `used`.
pub(crate) fn free_patch_id<G: EmitStore + ?Sized>(g: &mut G, used: &[u32; 4]) -> Option<u8> {
    let r = g.regions();
    (0..r.patches.len())
        .find(|&i| {
            let bit = 1u32 << (i % 32);
            r.patches_free.get(i / 32).is_some_and(|w| w & bit != 0)
                && used.get(i / 32).is_none_or(|w| w & bit == 0)
        })
        .and_then(|i| u8::try_from(i + 1).ok())
}
