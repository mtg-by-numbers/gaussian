//! `CAST` during a resolution (CR 608.2g, 118.9; 05 "Cast during
//! resolution"): the set ops' cast, its single-candidate flag
//! [`cast_flag::ONE`] and the candidate test they share.
//!
//! A candidate is a member of a set register whose face is castable, which
//! has a spell (CR 305.9: never a land, but with [`cast_flag::PLAY`] a land face is
//! played), whose mana value is at most the op's
//! cap (CR 601.2h) and which, if it is a legendary instant or sorcery, has a
//! controlled phased-in legend (CR 205.4e). Without `ONE` the first such
//! member in slot order leaves the register and is cast (a "may" asks first).
//! With `ONE` the op prunes the register to those candidates and casts at most
//! one: none ends it, one is cast, and two or more ask the caster which
//! (`Choose` kind `SET`, `control::choose::set`), the others staying where
//! they are. With `ANY` the caster picks the candidates one at a time, each
//! pick cast before the next pick list (min 0, `DONE`) is posed.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::{Tail, cast_flag};
use crate::exec::{Exec, ExecError, Routine};

/// The flags `CAST` knows.
const FLAGS: u16 = cast_flag::FREE
    | cast_flag::MAY
    | cast_flag::BY
    | cast_flag::TRANSFORMED
    | cast_flag::ONE
    | cast_flag::ANY
    | cast_flag::MADNESS
    | cast_flag::SUSPEND
    | cast_flag::ANY_TYPE
    | cast_flag::PLAY
    | cast_flag::INSTANT_FACE
    | cast_flag::SORCERY_FACE
    | cast_flag::PERMANENT_FACE
    | cast_flag::FACE_FILTER
    | cast_flag::INTO_EXILE
    | cast_flag::EXILE_FILTER;

/// What [`cast_flag::EXILE_FILTER`] is never without.
const EXILES_SOME: u16 = cast_flag::INTO_EXILE | cast_flag::FACE_FILTER;

/// The flags [`cast_flag::BY`] is never beside: another reader of `c`, and what only the
/// controller of the text does.
const NOT_BY: u16 = cast_flag::TRANSFORMED
    | cast_flag::MADNESS
    | cast_flag::SUSPEND
    | cast_flag::PLAY
    | cast_flag::FACE_FILTER;

const _: () = assert!(FLAGS == u16::MAX);

/// Whether `CAST` knows `flags`, and each of them beside the others.
const fn known(flags: u16) -> bool {
    let by = flags & cast_flag::BY != 0 && flags & NOT_BY != 0;
    let some = flags & cast_flag::EXILE_FILTER != 0 && flags & EXILES_SOME != EXILES_SOME;
    !by && !some
}

impl Exec<'_> {
    /// `CAST` (CR 608.2g, 118.9; 05 "Cast during resolution"): the first
    /// candidate, in slot order, whose mana value is at most the cap `c`
    /// (`#0xFFFF` none) leaves the set and is cast: [`ExecError::Cast`]
    /// asks the `Resolve` frame to push its `Cast` frame. With no candidate
    /// left the op is done. Candidates over the cap stay in the set.
    ///
    /// With [`cast_flag::ONE`] the op casts at most one: it prunes the set
    /// to the castable candidates and, when two or more are left, asks its
    /// controller which one ([`ExecError::Choose`] of kind `SET`), whose
    /// pick replaces the register so this op's re-run casts exactly it.
    ///
    /// With [`cast_flag::BY`] the seat in `c` casts and is asked ([`Exec::caster`], which the frame
    /// reads when the op stops); without it, and once the op is done, the controller does.
    pub(super) fn cast<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let mut done = self.cast_from::<J, L, G>(g, d, log, routine, ins, pc);
        if let Err(ExecError::Cast {
            card, flags, face, ..
        }) = &mut done
            && *flags & cast_flag::EXILE_FILTER != 0
        {
            let some = self.exiled_too(g, d, routine, (*card, *face), ins, pc)?;
            *flags &= !(cast_flag::EXILE_FILTER | (u16::from(!some) * cast_flag::INTO_EXILE));
        }
        if done.is_ok() {
            self.caster = None;
        }
        // CR 118.9: the frame gets the row whose cost is paid beside the question or the cast.
        let row = match ins.args[..] {
            [_, Arg::Imm(f), Arg::Imm(c)]
                if f & cast_flag::MADNESS != 0 && c != 0xFFFF && done.is_err() =>
            {
                self.permit_row(g, c).map(|p| p.1)
            }
            _ => None,
        };
        self.aux = cast_flag::with_cost(self.aux, row);
        done
    }

    /// Whether card `o`, cast as `face`, is a spell the [`cast_flag::EXILE_FILTER`] of `ins` is about.
    #[inline(never)]
    fn exiled_too<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (o, face): (u32, u8),
        ins: &Instr,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        // A question first: the op runs again with its answer.
        if matches!(face, cast_flag::ASK_FACE | cast_flag::CHECK_MAY) {
            return Ok(true);
        }
        let k = usize::from(Self::imm(ins.args[2]));
        let of_face = Self::filter_at(routine, ins.args[2], pc, op)?;
        let f = (routine.consts.get(k + of_face.words()..))
            .and_then(gx_prog::filter::Filter::decode)
            .ok_or(ExecError::Operand { pc, op })?;
        // Engine point (CR 715.3a, wrong): the card in the graveyard is asked, and not the spell.
        let face = match gx_state::mutant::on("cast-exile-asks-the-card") {
            true => 0,
            false => face,
        };
        let would = self.as_spell(g, d, (o, face), (pc, op))?;
        Ok(self.face_passes(g, d, &f, (o, face), would))
    }

    /// [`Self::cast`] by the seat it finds.
    fn cast_from<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let flags = Self::imm(b);
        if !known(flags) {
            return Err(ExecError::Unsupported(op));
        }
        let Some((cap, asked)) = self.cast_terms(g, d, routine, (flags, c), pc, op)? else {
            return Ok(());
        };
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let opts = Cast {
            cap,
            transformed: flags & cast_flag::TRANSFORMED != 0,
            flags,
            asked: asked.as_ref(),
        };
        if flags & (cast_flag::ANY | cast_flag::ONE) != 0 {
            let any = flags & cast_flag::ANY != 0;
            let one = One {
                t,
                reg,
                a,
                opts,
                flags: flags & !(cast_flag::ANY | cast_flag::ONE | cast_flag::MAY),
                may: any || flags & cast_flag::MAY != 0,
                pc,
                op,
            };
            return if any {
                self.cast_any::<J, L, G>(g, d, log, one)
            } else {
                self.cast_one::<J, L, G>(g, d, log, one)
            };
        }
        let may = flags & cast_flag::MAY != 0;
        let mut from = 0;
        while let Some(o) = Self::member_from(g, t, reg, from) {
            let si = ObjRef::from_u32(o).slot as usize;
            from = si + 1;
            let mut mask = self.castable_now(g, d, o, opts, pc, op)?;
            if mask == 0 {
                continue;
            }
            let asked = self.aux & cast_flag::FACE_ASKED != 0;
            let may_done = self.aux & cast_flag::MAY_DONE != 0;
            if may && !asked && !may_done {
                return Err(ExecError::Cast {
                    pc,
                    card: o,
                    flags,
                    face: cast_flag::CHECK_MAY,
                    mode: mask,
                });
            }
            let at = reg + si / 64 * 8;
            let w = Self::word(g, at) & !(1u64 << (si % 64));
            if may && !asked {
                let playable = (self.aux & 7) as u8;
                self.aux = 0;
                if self.regs.r[7] == 0 || playable == 0 {
                    Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
                    continue;
                }
                mask = playable;
            }
            let flags = flags & !cast_flag::MAY;
            let pick = self.face_pick(g, o, mask, opts);
            // Two or more faces: the frame asks which before the card leaves.
            if pick != Some((cast_flag::ASK_FACE, mask)) {
                Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
            }
            let Some((face, mode)) = pick else {
                continue;
            };
            return self.cast_or_play(g, (o, face, mode), opts, flags, pc, op);
        }
        Ok(())
    }

    /// Hands the frame card `o`, picked as `face` in `mode`: a spell to cast, or a land, which is
    /// played and not cast (CR 305.1, 305.9).
    fn cast_or_play<G: EmitStore>(
        &mut self,
        g: &mut G,
        (o, face, mode): (u32, u8, u8),
        opts: Cast<'_>,
        flags: u16,
        pc: u16,
        op: Opcode,
    ) -> Result<(), ExecError> {
        let si = usize::from(ObjRef::from_u32(o).slot);
        let card = g.regions().slots.get(si).map_or(0, |s| s.card);
        if opts.plays(self.work.derive.prog, card, face) {
            let seat = self.caster_seat(g, pc, op)?;
            return self.play_land(g, (o, face, seat), pc);
        }
        Err(ExecError::Cast {
            pc,
            card: o,
            flags,
            face,
            mode,
        })
    }

    /// The face and mode set member `o` is cast as (CR 709.3, 716.3,
    /// 712.8b), its castable options being `mask`: the one option there is;
    /// with two or more, `(ASK_FACE, mask)` until the frame has asked; then
    /// the pick in register 7 among those it kept in `aux` (none: `None`).
    fn face_pick<G: EmitStore>(
        &mut self,
        g: &mut G,
        o: u32,
        mask: u8,
        opts: Cast<'_>,
    ) -> Option<(u8, u8)> {
        if opts.transformed || gx_state::mutant::on("face-pick-always-face-zero") {
            return Some((0, 0));
        }
        if self.aux & cast_flag::FACE_ASKED != 0 {
            return self.face_asked(g, o);
        }
        if mask.count_ones() >= 2 {
            return Some((cast_flag::ASK_FACE, mask));
        }
        self.option_at(g, o, mask, 0)
    }

    /// The face and mode picked for card `o` once the frame has asked
    /// ([`cast_flag::FACE_ASKED`]): the pick in register 7 among the options
    /// kept in `aux`, which this clears; `None` when none was left.
    pub(in crate::exec) fn face_asked<G: EmitStore>(
        &mut self,
        g: &mut G,
        o: u32,
    ) -> Option<(u8, u8)> {
        let mask = (self.aux & 7) as u8;
        let mut pick = self.regs.r.get(7).copied().unwrap_or(0);
        pick *= u32::from(!gx_state::mutant::on("face-pick-ignores-choice"));
        self.aux = 0;
        self.option_at(g, o, mask, pick)
    }

    /// The `pick`th of card `o`'s options that `mask` keeps.
    fn option_at<G: EmitStore>(&self, g: &mut G, o: u32, mask: u8, pick: u32) -> Option<(u8, u8)> {
        let at = (0..3).filter(|i| mask & (1 << i) != 0).nth(pick as usize)?;
        let s = g
            .regions()
            .slots
            .get(ObjRef::from_u32(o).slot as usize)
            .copied()?;
        let n = g.regions().n;
        crate::control::resolve::begin_cast::options_of(self.work.derive.prog, &s, n)
            .get(at)
            .copied()
            .flatten()
    }

    /// `CAST` with [`cast_flag::ONE`] (CR 608.2g, 608.2d): one pass over the
    /// set register clears every member that is not a castable candidate now
    /// and counts the rest. None left ends the op; exactly one is cleared and
    /// cast, so the op's re-run over an empty register ends it; two or more
    /// ask the controller to pick one and leave the register whole for that
    /// choice's delivery to overwrite.
    fn cast_one<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        one: One<'_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let One {
            t,
            reg,
            a,
            opts,
            flags,
            may,
            pc,
            op,
        } = one;
        // "You may cast one" is one pick list with none on it (CR 608.2d): the
        // re-run after the pick (or after a face question, which rewrites
        // `aux`) casts what is left without asking again.
        let asked = self.aux & (cast_flag::SET_ASKED | cast_flag::FACE_ASKED) != 0;
        self.aux &= !cast_flag::SET_ASKED;
        let (mut left, mut faces) = (0u8, 0u8);
        let mut from = 0;
        while let Some(o) = Self::member_from(g, t, reg, from) {
            let si = ObjRef::from_u32(o).slot as usize;
            from = si + 1;
            let mask = self.castable_now(g, d, o, opts, pc, op)?;
            if mask != 0 {
                left = left.saturating_add(1);
                faces = mask;
                continue;
            }
            let at = reg + si / 64 * 8;
            let w = Self::word(g, at) & !(1u64 << (si % 64));
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        match left {
            0 => Ok(()),
            1 if !may || asked => {
                let o = Self::member_from(g, t, reg, 0).ok_or(ExecError::Operand { pc, op })?;
                let pick = self.face_pick(g, o, faces, opts);
                if pick != Some((cast_flag::ASK_FACE, faces)) {
                    for w in (0..t.len).step_by(8) {
                        Self::put_word::<J, L, G>(g, d, log, reg + w, 0, pc)?;
                    }
                }
                let Some((face, mode)) = pick else {
                    return Ok(());
                };
                self.cast_or_play(g, (o, face, mode), opts, flags, pc, op)
            }
            _ => {
                let seat = self.caster_seat(g, pc, op)?;
                self.aux |= cast_flag::SET_ASKED * u32::from(may);
                Err(ExecError::Choose {
                    pc,
                    kind: crate::control::choose::kind::SET,
                    seat,
                    min: u8::from(!may),
                    max: 1,
                    reg: Self::imm(a) as u8,
                })
            }
        }
    }

    /// `CAST` with [`cast_flag::ANY`] (CR 608.2g, 608.2d, 107.1c): "cast any
    /// number of them". Set register `a` keeps the candidates not yet cast and
    /// register `a + 1` is the pick list: the op prunes `a` to the castable
    /// candidates, copies it into `a + 1` and asks its controller for one card
    /// or `DONE` (`Choose` kind `SET` on `a + 1`, min 0). The re-run reads the
    /// pick: none ends the op and the rest stay where they are; a card leaves
    /// `a` and is cast, and the op runs again once its `Cast` frame pops.
    /// Every pick leaves `a`, so the op ends after at most one pick list per
    /// candidate.
    fn cast_any<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        any: One<'_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let One {
            t,
            reg,
            a,
            opts,
            flags,
            pc,
            op,
            ..
        } = any;
        let bad = ExecError::Operand { pc, op };
        let list = Self::imm(a).checked_add(1).ok_or(bad)?;
        let pick = t.reg(usize::from(list)).ok_or(bad)?;
        let set_asked = self.aux & cast_flag::SET_ASKED != 0;
        let face_asked = self.aux & cast_flag::FACE_ASKED != 0;
        self.aux &= !cast_flag::SET_ASKED;
        if set_asked || face_asked {
            let Some(o) = Self::member_from(g, t, pick, 0) else {
                // `DONE`, or a chooser who left (CR 800.4a): nothing more is cast.
                return Ok(());
            };
            let si = ObjRef::from_u32(o).slot as usize;
            let at = reg + si / 64 * 8;
            let w = Self::word(g, at) & !(1u64 << (si % 64));
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
            let mask = self.castable_now(g, d, o, opts, pc, op)?;
            let face = if mask == 0 {
                None
            } else {
                self.face_pick(g, o, mask, opts)
            };
            // Two or more faces: the pick stays in `a + 1` while the frame asks which.
            if face != Some((cast_flag::ASK_FACE, mask)) {
                Self::fill::<J, L, G>(g, d, log, (t, pick), None, pc)?;
            }
            if let Some((face, mode)) = face {
                if gx_state::mutant::on("cast-any-casts-one") {
                    Self::fill::<J, L, G>(g, d, log, (t, reg), None, pc)?;
                }
                return Err(ExecError::Cast {
                    pc,
                    card: o,
                    flags,
                    face,
                    mode,
                });
            }
            // The pick is no longer castable: its face answer, if any, is spent.
            self.aux = 0;
        }
        let mut left = false;
        let mut from = 0;
        while let Some(o) = Self::member_from(g, t, reg, from) {
            let si = ObjRef::from_u32(o).slot as usize;
            from = si + 1;
            if self.castable_now(g, d, o, opts, pc, op)? != 0 {
                left = true;
                continue;
            }
            let at = reg + si / 64 * 8;
            let w = Self::word(g, at) & !(1u64 << (si % 64));
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        if !left {
            return Ok(());
        }
        Self::fill::<J, L, G>(g, d, log, (t, pick), Some(reg), pc)?;
        let seat = self.caster_seat(g, pc, op)?;
        self.aux |= cast_flag::SET_ASKED;
        Err(ExecError::Choose {
            pc,
            kind: crate::control::choose::kind::SET,
            seat,
            min: 0,
            max: 1,
            reg: u8::try_from(list).map_err(|_| bad)?,
        })
    }

    /// Writes set register `dst` (a byte offset in tail `t`) as a copy of
    /// register `src`, or empties it with `None`.
    fn fill<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (t, dst): (Tail, usize),
        src: Option<usize>,
        pc: u16,
    ) -> Result<(), ExecError> {
        for w in (0..t.len).step_by(8) {
            let v = src.map_or(0, |s| Self::word(g, s + w));
            Self::put_word::<J, L, G>(g, d, log, dst + w, v, pc)?;
        }
        Ok(())
    }

    /// What a `CAST` may cast: the most mana value, and the filter of [`cast_flag::FACE_FILTER`].
    /// `None` for a cap or a caster that is not known, and when who casts has left while the text goes
    /// on (CR 608.2m, 800.4a): they cast nothing.
    #[inline]
    fn cast_terms<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (flags, c): (u16, Arg),
        pc: u16,
        op: Opcode,
    ) -> Result<Option<(u32, Option<gx_prog::filter::Filter>)>, ExecError>
    where
        G::Derived: Buffer,
    {
        self.need_flush(pc)?;
        let mut named = None;
        if flags & cast_flag::BY != 0 {
            let Some(who) = self.val(routine, c, pc, op)? else {
                self.aux = 0;
                return Ok(None);
            };
            let (who, cap) = cast_flag::by(who);
            named = Some(cap);
            // Engine point (CR 608.2g): wrong, the controller of the text casts it.
            if !gx_state::mutant::on("cast-by-the-texts-controller") {
                self.caster = Some(Self::seat(g, who, pc, op)?);
            }
        }
        let ctl = self.caster_seat(g, pc, op)?;
        if super::super::each::left(g, ctl) {
            self.aux = 0;
            return Ok(None);
        }
        self.aux &= !cast_flag::EXILES;
        if let Some(cap) = named {
            return Ok(Some((cap, None)));
        }
        if flags & cast_flag::MADNESS != 0 {
            return Ok(Some((0xFFFF, None)));
        }
        if flags & cast_flag::FACE_FILTER != 0 {
            let f = self.face_filter(g, d, routine, c, pc, op)?;
            return Ok(Some((0xFFFF, Some(f))));
        }
        Ok(self.val(routine, c, pc, op)?.map(|cap| (cap, None)))
    }

    /// The seat that casts and is asked: the one [`cast_flag::BY`] names, else the controller of
    /// the resolving text.
    fn caster_seat<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        pc: u16,
        op: Opcode,
    ) -> Result<u8, ExecError> {
        if let Some(by) = self.caster {
            return Ok(by);
        }
        let ctl = self
            .ctx
            .slots
            .get(gx_prog::op::Ctx::Controller as usize)
            .copied()
            .unwrap_or(0);
        Self::seat(g, ctl, pc, op)
    }

    /// The options of set member `o` that may be cast right now, as a mask
    /// over `begin_cast::options_of` (0: not a candidate). An option needs a
    /// spell (CR 305.9), a mana value at most `cap` (CR 601.2h; for a split
    /// card, only the half being cast, CR 709.3a, 601.3e) and, for a
    /// legendary instant or sorcery, a controlled phased-in legend (CR
    /// 205.4e). A transformed cast has its one option, face 1.
    #[inline]
    fn castable_now<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        o: u32,
        opts: Cast<'_>,
        pc: u16,
        op: Opcode,
    ) -> Result<u8, ExecError>
    where
        G::Derived: Buffer,
    {
        let si = ObjRef::from_u32(o).slot as usize;
        let prog = self.work.derive.prog;
        let n = g.regions().n;
        let Some(s) = g.regions().slots.get(si).copied() else {
            return Ok(0);
        };
        let faces = if opts.transformed {
            let face = cast_candidate_face(prog, s.card, s.face, s.status, true);
            [face.map(|f| (f, 0)), None, None]
        } else {
            crate::control::resolve::begin_cast::options_of(prog, &s, n)
        };
        let mut mask = 0;
        for (i, (face, _)) in faces
            .into_iter()
            .enumerate()
            .filter_map(|(i, x)| Some((i, x?)))
        {
            let would = self.as_spell(g, d, (o, face), (pc, op))?;
            let asked = opts
                .asked
                .is_none_or(|f| self.face_passes(g, d, f, (o, face), would));
            if asked
                && (opts.plays(prog, s.card, face)
                    || self.face_castable(g, d, (s.card, face, would), opts, (pc, op))?)
            {
                mask |= 1 << i;
            }
        }
        Ok(mask)
    }

    /// The filter of [`cast_flag::FACE_FILTER`], with the view it reads pulled.
    #[inline(never)]
    fn face_filter<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        c: Arg,
        pc: u16,
        op: Opcode,
    ) -> Result<gx_prog::filter::Filter, ExecError>
    where
        G::Derived: Buffer,
    {
        self.pull_chars(g, d, pc)?;
        Self::filter_at(routine, c, pc, op)
    }

    /// What card `o` cast as `face` by the player who casts would be, in a game where its face does
    /// not say it (CR 601.3e; [`gx_view::chars::as_spell`]).
    fn as_spell<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (o, face): (u32, u8),
        (pc, op): (u16, Opcode),
    ) -> Result<Option<ChEntry>, ExecError>
    where
        G::Derived: Buffer,
    {
        use gx_prog::side::{ZONE_SCOPE, flag};
        if self.work.derive.prog.side_flags() & flag(ZONE_SCOPE) == 0 {
            return Ok(None);
        }
        let spell = gx_view::chars::Would::Spell {
            by: self.caster_seat(g, pc, op)?,
            face,
            down: None,
        };
        let slot = usize::from(ObjRef::from_u32(o).slot);
        let w = &mut self.work.derive;
        gx_view::chars::as_spell(&*g, d, &w.prog, &mut w.work, (slot, spell))
            .map_err(|e| crate::exec::error::derive_err(pc)(e))
    }

    /// Whether card `o` cast as `face` is a spell that passes `f`: its characteristics
    /// are that face's alone, the mana value too (CR 601.3e, 709.3a, 715.3a; [`super::face_value`]).
    #[inline(never)]
    fn face_passes<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &gx_prog::filter::Filter,
        (o, face): (u32, u8),
        would: Option<ChEntry>,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let prog = self.work.derive.prog;
        let si = ObjRef::from_u32(o).slot as usize;
        let Some((card, owner)) = g.regions().slots.get(si).map(|s| (s.card, s.owner())) else {
            return false;
        };
        let mut e = would.unwrap_or_else(|| gx_view::chars::face_entry(prog, card, face));
        // A face does not say whose card it is.
        let sig = u128::from_le_bytes(e.signature);
        e.signature = crate::control::cast::origin_sig::owned(sig, owner).to_le_bytes();
        self.entry_passes(g, d, f, o, &e)
    }

    /// Whether face `face` of `card` may be cast now (see [`Self::castable_now`]).
    fn face_castable<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (card, face, would): (u16, u8, Option<ChEntry>),
        opts: Cast<'_>,
        (pc, op): (u16, Opcode),
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let prog = self.work.derive.prog;
        // CR 305.9, 608.2g: a card with no spell (a land) is never cast; it
        // stays in the set like one over the cap.
        if prog.spell(card, face).is_none() {
            return Ok(false);
        }
        // CR 202.3b: a back face cast transformed has the front's mana value.
        let front = opts.transformed || gx_state::mutant::on("face-cap-on-face-zero");
        let valued = if front { 0 } else { face };
        if opts.cap != 0xFFFF && super::face_value(prog, card, valued) > opts.cap {
            return Ok(false);
        }
        // CR 205.4e, 608.2g: a legendary instant or sorcery cannot be cast
        // without a controlled phased-in legendary creature or planeswalker,
        // so do not pose the "may" choice or emit ExecError::Cast.
        let printed = prog.face(card, face);
        // CR 601.3e, 715.3a: the type asked for is that of the face being cast.
        if !super::face_fits(
            opts.flags,
            would.map_or(printed.types, |e| gx_view::chars::types(&e)),
        ) {
            return Ok(false);
        }
        if crate::control::cast::legend::is_legendary_spell(printed.types, printed.supertypes) {
            let seat = self.caster_seat(g, pc, op)?;
            return self.controls_legend(g, d, seat, pc);
        }
        Ok(true)
    }
}

/// One `CAST` op with [`cast_flag::ONE`] as [`Exec::cast_one`] reads it: the
/// set register it walks, the register's index (the `Choose` error names it),
/// the op's operands and where the instruction is.
#[derive(Clone, Copy)]
struct One<'a> {
    /// The frame's set tail and the register's byte offset in it.
    t: Tail,
    /// Byte offset of the register.
    reg: usize,
    /// The op's `a` operand, the set index a `SET` choice delivers into.
    a: Arg,
    /// The cap and the transformed bit.
    opts: Cast<'a>,
    /// The op's flags without `ONE` and `MAY`: what the single candidate is cast with.
    flags: u16,
    /// The op's `MAY` flag: the pick may be none, and one candidate is asked too.
    may: bool,
    /// The instruction's index in the routine.
    pc: u16,
    /// The op itself, for an operand error.
    op: Opcode,
}

/// What a `CAST` op asks of each candidate besides the object: its
/// mana-value cap (`0xFFFF` none, CR 601.2h) and whether it is cast
/// transformed (CR 712.8a).
#[derive(Clone, Copy)]
struct Cast<'a> {
    /// The cap from the op's `c` operand.
    cap: u32,
    /// The op's `TRANSFORMED` flag: face 1 is the one cast.
    transformed: bool,
    /// The op's flags, for the kind of face it casts ([`super::face_fits`]).
    flags: u16,
    /// The filter a face has to pass ([`cast_flag::FACE_FILTER`]).
    asked: Option<&'a gx_prog::filter::Filter>,
}

impl Cast<'_> {
    /// Whether face `face` of `card` is one this op plays as a land ([`cast_flag::PLAY`]).
    fn plays(&self, prog: &dyn gx_view::ce::part::Program, card: u16, face: u8) -> bool {
        self.flags & cast_flag::PLAY != 0 && crate::exec::route::is_land(prog, card, face)
    }
}

/// Face index a `CAST` candidate uses, or `None` when a transformed cast is
/// impossible for this object (CR 712.8a, 310.12b).
fn cast_candidate_face(
    prog: &dyn gx_view::ce::part::Program,
    card: u16,
    face: u8,
    st: u16,
    transformed: bool,
) -> Option<u8> {
    if !transformed {
        return Some(face);
    }
    if st & (zone::status::TOKEN | zone::status::COPY) != 0
        || prog.layout(card) != gx_view::ce::part::layout::TRANSFORMING
        || prog.face(card, 1).types & crate::control::cast::UNCASTABLE != 0
    {
        return None;
    }
    Some(1)
}
