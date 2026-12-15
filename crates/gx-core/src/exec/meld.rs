//! `gx-core::exec::meld`: `MELD` op (CR 701.42a-c, 713.1a, 713.6).

use gx_prog::op::{Arg, Ctx};
use gx_state::event::emit::{face_change, pile};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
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

fn pair_slots<G: EmitStore + ?Sized>(g: &mut G, a: usize, b: usize) -> Option<(usize, Slot, Slot)> {
    let r = g.regions();
    if zone::bit(r.free, a) || zone::bit(r.free, b) {
        return None;
    }
    Some((r.n, *r.slots.get(a)?, *r.slots.get(b)?))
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
    #[cold]
    #[inline(never)]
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
        let run = (g, d, log, chance);
        if self.iter > 0 {
            let aux = core::mem::take(&mut self.aux);
            if aux & MELD_ENTERED != 0 {
                return self.finish_meld(run.0, (a, b), (aux & SLOT_MASK) as usize);
            }
            if aux & MELD_EXILED != 0 {
                let s = (
                    (aux & SLOT_MASK) as usize,
                    ((aux >> 15) & SLOT_MASK) as usize,
                );
                return self.meld_enter::<J, L, G, C>(run, (a, b, meld_card), s, pc);
            }
            return Ok(());
        }
        let (Some(va), Some(vb)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return self.kill_pair(a, b);
        };
        let (Some(sa_i), Some(sb_i)) = (live_existing(run.0, va), live_existing(run.0, vb)) else {
            return self.kill_pair(a, b);
        };
        if sa_i == sb_i {
            return self.kill_pair(a, b);
        }
        let Some((n, sa, sb)) = pair_slots(run.0, sa_i, sb_i) else {
            return self.kill_pair(a, b);
        };
        let (bf, ex) = (zone::battlefield(n), zone::exile(n));
        if sa.zone == ex && sb.zone == ex {
            return self.meld_enter::<J, L, G, C>(run, (a, b, meld_card), (sa_i, sb_i), pc);
        }
        if sa.zone != bf || sb.zone != bf || (sa.pile | sb.pile) != 0 {
            return self.kill_pair(a, b);
        }
        self.meld_exile::<J, L, G, C>(run, (a, b, meld_card), (sa_i, sb_i), pc)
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
        let Some((n, sl_a, sl_b)) = pair_slots(g, sa_i, sb_i) else {
            return self.kill_pair(args.0, args.1);
        };
        let ok = [(sa_i, sl_a), (sb_i, sl_b)]
            .iter()
            // Engine point (CR 701.42a): wrong, a card another player owns or controls melds.
            .all(|&(i, s)| {
                (u32::from(ctl(i)) == you && u32::from(s.owner()) == you)
                    || gx_state::mutant::on("meld-takes-others-cards")
            })
            && !each::left(g, sl_a.owner());
        if !ok {
            return self.kill_pair(args.0, args.1);
        }
        let to_ex = pack_dest(zone::exile(n), Pos::Top);
        for (si, inc) in [(sa_i, sl_a.incarnation), (sb_i, sl_b.incarnation)] {
            let ev = Event::zone_move(0, obj_u32(si, inc), to_ex, Cause::Exile);
            self.stage(ev, pc)?;
        }
        self.aux = MELD_EXILED | (sa_i as u32 & SLOT_MASK) | ((sb_i as u32 & SLOT_MASK) << 15);
        self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
        self.aux = 0;
        self.meld_enter::<J, L, G, C>((g, d, log, chance), args, (sa_i, sb_i), pc)
    }

    fn meld_enter<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        (g, d, log, chance): Run<'_, G, L, C>,
        (a, b, named): Args,
        (sa_i, sb_i): (usize, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let Some((n, sl_a, sl_b)) = pair_slots(g, sa_i, sb_i) else {
            return self.kill_pair(a, b);
        };
        let (bf, ex, owner) = (zone::battlefield(n), zone::exile(n), sl_a.owner());
        let (bad, prog) = (
            status::TOKEN | status::COPY | status::CARRIED,
            self.work.derive.prog,
        );
        // Card 0 asks for the card the first card's pair makes (CR 701.42b, 713.1),
        // so a compiled routine names no card id.
        let meld_card = match named {
            0 => prog.meld_pair(sl_a.card).map_or(0, |(_, m)| m),
            m => m,
        };
        let back = prog.face(meld_card, 0);
        let pair_ok = [(sl_a, sl_b), (sl_b, sl_a)].iter().all(|(x, y)| {
            x.zone == ex
                && x.pile == 0
                && x.status & bad == 0
                && x.owner() == owner
                && prog.layout(x.card) == layout::MELD
                && (prog.meld_pair(x.card) == Some((y.card, meld_card))
                    // Engine point (CR 701.42b): wrong, any two meld cards meld.
                    || gx_state::mutant::on("meld-ignores-pair"))
        });
        if !(pair_ok
            && meld_card != 0
            && sl_a.card != sl_b.card
            && usize::from(owner) < n
            && !each::left(g, owner)
            && back != Face::default()
            && back.types & SPELL_TYPES == 0)
        {
            return self.kill_pair(a, b);
        }
        let ex_a = obj_u32(sa_i, sl_a.incarnation);
        let ex_b = obj_u32(sb_i, sl_b.incarnation);
        let made_a = obj_u32(sa_i, zone::next_incarnation(sl_a.incarnation));
        let comp1 = pile::pack_comp(sl_b.card, 0, owner, (sl_b.cmdr & 3) << 2);
        let mv =
            Event::zone_move(0, ex_a, pack_dest(bf, Pos::Bottom), Cause::Meld).with_seat(owner);
        let sf = Event::new(K::SetFace, 0)
            .with_a(made_a)
            .with_b(comp1)
            .with_c(u32::from(meld_card));
        let ce =
            Event::zone_move(0, ex_b, pack_dest(zone::NONE, Pos::Top), Cause::Cease).with_b(made_a);
        // Engine point (CR 701.42a): wrong, the second card is left in exile
        // beside the melded permanent.
        let keep_second = gx_state::mutant::on("meld-second-card-stays");
        for (i, ev) in [mv, sf.with_cause(face_change::MELD), ce]
            .into_iter()
            .enumerate()
        {
            if !(keep_second && i == 2) {
                self.stage(ev, pc)?;
            }
        }
        self.aux = MELD_ENTERED | (sa_i as u32 & SLOT_MASK);
        self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
        self.aux = 0;
        self.finish_meld(g, (a, b), sa_i)
    }

    fn finish_meld<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (a, b): (Arg, Arg),
        si: usize,
    ) -> Result<(), ExecError> {
        let r = g.regions();
        let ok = r
            .slots
            .get(si)
            .filter(|s| !zone::bit(r.free, si) && s.zone == zone::battlefield(r.n) && s.pile != 0);
        match ok {
            Some(s) => self.set(a, obj_u32(si, s.incarnation)),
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
