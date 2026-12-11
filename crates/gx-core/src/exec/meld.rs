//! `gx-core::exec::meld`: `MELD` op (CR 701.42a-c, 713.1a, 713.6).

use gx_prog::op::{Arg, Ctx};
use gx_state::event::emit::{face_change, pile};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, layout};
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::faces::SPELL_TYPES;
use super::super::{Exec, ExecError, derive_err, each, live_existing};
use super::At;

const MELD_EXILED: u32 = 1 << 31;
const MELD_ENTERED: u32 = 1 << 30;
const SLOT_MASK: u32 = (1 << 15) - 1;

fn obj_u32(slot: usize, incarnation: u16) -> u32 {
    ObjRef {
        slot: slot as u16,
        incarnation,
    }
    .to_u32()
}

type Run<'a, G, L, C> = (
    &'a mut G,
    &'a mut <G as EmitStore>::Derived,
    &'a mut L,
    &'a mut C,
);
type Args = (Arg, Arg, u16);

impl Exec<'_> {
    /// Runs `MELD a, b, #melded_card` (CR 701.42a-c, 713.1a, 713.6).
    pub(super) fn meld_step<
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
        let (op, pc, [a, b, c]) = (at.ins.op, at.pc, at.ins.args);
        self.need_flush(pc)?;
        let Some(raw) = self.val(at.routine, c, pc, op)? else {
            return self.kill_pair(a, b);
        };
        let meld_card = u16::try_from(raw).map_err(|_| ExecError::Operand { pc, op })?;
        if self.iter > 0 {
            return self.meld_resume::<J, L, G, C>((g, d, log, chance), (a, b, meld_card), pc);
        }
        let Some((sa_i, sb_i)) = self.meld_slots(g, at)? else {
            return self.kill_pair(a, b);
        };
        let (n, za, zb, piled) = {
            let r = g.regions();
            let (Some(&sa), Some(&sb)) = (r.slots.get(sa_i), r.slots.get(sb_i)) else {
                return self.kill_pair(a, b);
            };
            (r.n, sa.zone, sb.zone, (sa.pile | sb.pile) != 0)
        };
        let (bf, ex) = (zone::battlefield(n), zone::exile(n));
        if za == ex && zb == ex {
            return self.meld_enter::<J, L, G, C>(
                (g, d, log, chance),
                (a, b, meld_card),
                (sa_i, sb_i),
                pc,
            );
        }
        if za != bf || zb != bf || piled {
            return self.kill_pair(a, b);
        }
        self.meld_exile::<J, L, G, C>((g, d, log, chance), (a, b, meld_card), (sa_i, sb_i), pc)
    }

    fn meld_resume<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        run: Run<'_, G, L, C>,
        args: Args,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let aux = core::mem::take(&mut self.aux);
        if aux & MELD_ENTERED != 0 {
            return self.finish_meld(run.0, args.0, args.1, (aux & SLOT_MASK) as usize);
        }
        if aux & MELD_EXILED != 0 {
            let slots = (
                (aux & SLOT_MASK) as usize,
                ((aux >> 15) & SLOT_MASK) as usize,
            );
            return self.meld_enter::<J, L, G, C>(run, args, slots, pc);
        }
        Ok(())
    }

    fn meld_slots<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<Option<(usize, usize)>, ExecError> {
        let (op, pc, [a, b, _]) = (at.ins.op, at.pc, at.ins.args);
        let (Some(va), Some(vb)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return Ok(None);
        };
        let (Some(sa), Some(sb)) = (live_existing(g, va), live_existing(g, vb)) else {
            return Ok(None);
        };
        Ok((sa != sb).then_some((sa, sb)))
    }

    fn meld_exile<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        (g, d, log, chance): Run<'_, G, L, C>,
        args: Args,
        (sa_i, sb_i): (usize, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let (v, you) = (d.view(), self.ctx_of(Ctx::Controller));
        let ctl = |si| gx_view::chars::get(&v, si).map_or(u8::MAX, |e| e.controller());
        let (ex, sl_a, sl_b) = {
            let r = g.regions();
            let (Some(&sa), Some(&sb)) = (r.slots.get(sa_i), r.slots.get(sb_i)) else {
                return self.kill_pair(args.0, args.1);
            };
            (zone::exile(r.n), sa, sb)
        };
        let ok = u32::from(ctl(sa_i)) == you
            && u32::from(ctl(sb_i)) == you
            && u32::from(sl_a.owner()) == you
            && u32::from(sl_b.owner()) == you
            && !each::left(g, sl_a.owner());
        if !ok {
            return self.kill_pair(args.0, args.1);
        }
        let to_ex = pack_dest(ex, Pos::Top);
        for (si, inc) in [(sa_i, sl_a.incarnation), (sb_i, sl_b.incarnation)] {
            self.stage(
                Event::zone_move(0, obj_u32(si, inc), to_ex, Cause::Exile),
                pc,
            )?;
        }
        self.aux = MELD_EXILED | (sa_i as u32 & SLOT_MASK) | ((sb_i as u32 & SLOT_MASK) << 15);
        self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
        self.aux = 0;
        self.meld_enter::<J, L, G, C>((g, d, log, chance), args, (sa_i, sb_i), pc)
    }

    fn meld_enter<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        (g, d, log, chance): Run<'_, G, L, C>,
        (a, b, meld_card): Args,
        (sa_i, sb_i): (usize, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (n, sl_a, sl_b) = {
            let r = g.regions();
            let (Some(&sa), Some(&sb)) = (r.slots.get(sa_i), r.slots.get(sb_i)) else {
                return self.kill_pair(a, b);
            };
            if zone::bit(r.free, sa_i) || zone::bit(r.free, sb_i) {
                return self.kill_pair(a, b);
            }
            (r.n, sa, sb)
        };
        let (bf, ex, owner) = (zone::battlefield(n), zone::exile(n), sl_a.owner());
        let bad = status::TOKEN | status::COPY | status::CARRIED;
        let prog = self.work.derive.prog;
        let back = prog.face(meld_card, 0);
        let ok = sl_a.zone == ex
            && sl_b.zone == ex
            && (sl_a.pile | sl_b.pile) == 0
            && (sl_a.status | sl_b.status) & bad == 0
            && sl_b.owner() == owner
            && usize::from(owner) < n
            && !each::left(g, owner)
            && sl_a.card != sl_b.card
            && prog.layout(sl_a.card) == layout::MELD
            && prog.layout(sl_b.card) == layout::MELD
            && prog.meld_pair(sl_a.card) == Some((sl_b.card, meld_card))
            && prog.meld_pair(sl_b.card) == Some((sl_a.card, meld_card))
            && back != Face::default()
            && back.types & SPELL_TYPES == 0;
        if !ok {
            return self.kill_pair(a, b);
        }
        let ex_a = obj_u32(sa_i, sl_a.incarnation);
        let ex_b = obj_u32(sb_i, sl_b.incarnation);
        let made_a = obj_u32(sa_i, zone::next_incarnation(sl_a.incarnation));
        let comp1 = pile::pack_comp(sl_b.card, 0, owner, (sl_b.cmdr & 3) << 2);
        let mv = Event::zone_move(0, ex_a, pack_dest(bf, Pos::Bottom), Cause::Meld);
        let sf = Event::new(K::SetFace, 0)
            .with_a(made_a)
            .with_b(comp1)
            .with_c(u32::from(meld_card));
        let ce = Event::zone_move(0, ex_b, pack_dest(zone::NONE, Pos::Top), Cause::Cease);
        self.stage(mv.with_seat(owner), pc)?;
        self.stage(sf.with_cause(face_change::MELD), pc)?;
        self.stage(ce.with_b(made_a), pc)?;
        self.aux = MELD_ENTERED | (sa_i as u32 & SLOT_MASK);
        self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
        self.aux = 0;
        self.finish_meld(g, a, b, sa_i)
    }

    fn finish_meld<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        a: Arg,
        b: Arg,
        si: usize,
    ) -> Result<(), ExecError> {
        let r = g.regions();
        let melded = r
            .slots
            .get(si)
            .filter(|s| !zone::bit(r.free, si) && s.zone == zone::battlefield(r.n) && s.pile != 0)
            .map(|s| obj_u32(si, s.incarnation));
        match melded {
            Some(o) => self.set(a, o),
            None => self.kill(a),
        }
        self.kill(b);
        Ok(())
    }

    fn kill_pair(&mut self, a: Arg, b: Arg) -> Result<(), ExecError> {
        self.kill(a);
        self.kill(b);
        Ok(())
    }
}
