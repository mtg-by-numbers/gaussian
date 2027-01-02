//! `COPY_STACK_OBJECT_TO dst, spell, cand` (CR 707.10d, 707.10e): a copy of
//! `spell` controlled by the routine's controller that targets `cand` for each
//! of its targets, with no choice made. No copy (`dst` dead) when `cand` is not
//! a legal target for each target: the `Resolve` frame answers
//! [`ExecError::Legal`] before the copy exists.

use super::copy_original::CopyOriginal;
use super::{Exec, ExecError, Routine};
use crate::control::cast::{cost_link, paid_object};
use crate::control::resolve::splice;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::store::ObjRef;

/// [`Exec::aux`] once the frame has said `cand` is legal: the op runs again and
/// makes the copy.
const LEGAL: u32 = 1 << 29;

impl Exec<'_> {
    /// Asks whether `cand` is a legal target; true once the frame has said so
    /// (the op then makes the copy). Else the op yields [`ExecError::Legal`], or
    /// kills `dst` when an operand is dead.
    pub(super) fn copy_legal(
        &mut self,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<bool, ExecError> {
        if self.aux == LEGAL {
            self.aux = 0;
            return Ok(true);
        }
        let [a, b, c] = ins.args;
        let (Some(spell), Some(cand), Some(by)) = (
            self.val(routine, b, pc, ins.op)?,
            self.val(routine, c, pc, ins.op)?,
            self.val(routine, Self::copy_seat(ins), pc, ins.op)?,
        ) else {
            self.kill(a);
            return Ok(false);
        };
        let Arg::Reg(dst) = a else {
            return Err(ExecError::Operand { pc, op: ins.op });
        };
        self.aux = LEGAL;
        Err(ExecError::Legal {
            pc,
            spell,
            cand,
            by: by as u8,
            dst,
        })
    }

    /// The copy's controller: the routine's.
    pub(super) fn copy_controller() -> Arg {
        Arg::Ctx(Ctx::Controller)
    }

    /// Who controls the copy `ins` makes: the routine's controller for `TO`, the seat `FOR`
    /// holds in its own register on entry (CR 112.2), else the seat the op names.
    pub(super) fn copy_seat(ins: &Instr) -> Arg {
        match ins.op {
            Opcode::CopyStackObjectTo => Self::copy_controller(),
            Opcode::CopyStackObjectFor => ins.args[0],
            _ => ins.args[2],
        }
    }

    /// Stages the copy's targets: `cand` for each entry of the original's run
    /// (CR 707.10d, 707.10e), in the batch of the `CopyStack` that made it.
    pub(super) fn stage_copy_target<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        (cand, copy, orig): (Arg, ObjRef, &CopyOriginal),
        pc: u16,
    ) -> Result<(), ExecError> {
        // Scoped wrong engine (CR 707.10e): the copy keeps the original's target.
        if gx_state::mutant::on("copy-to-keeps-target") {
            return Ok(());
        }
        let v = self.val(routine, cand, pc, Opcode::CopyStackObjectTo)?;
        // The copy moves onto the stack: a new incarnation of its slot (CR 400.7).
        let now = ObjRef {
            incarnation: gx_state::zone::next_incarnation(copy.incarnation),
            ..copy
        };
        let (was, n) = orig.run(g);
        for (i, &t) in was.iter().enumerate().take(n) {
            // A place with no target has none in the copy (CR 707.10).
            if t == stack_word::UNCHOSEN {
                continue;
            }
            let ev = Event::new(K::StackWord, 0)
                .with_a(now.to_u32())
                .with_b(v.unwrap_or(stack_word::UNCHOSEN))
                .with_c(stack_word::c(stack_word::TARGETS, i as u8, n as u8));
            self.stage(ev, pc)?;
        }
        Ok(())
    }

    /// Stages the marks of the cards spliced onto the original as the copy's own
    /// (CR 707.10, 702.47a), in the batch of the `CopyStack` that made it.
    #[cold]
    #[inline(never)]
    pub(super) fn stage_spliced<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        copy: ObjRef,
        orig: ObjRef,
        pc: u16,
    ) -> Result<(), ExecError> {
        // Engine point (CR 707.10): wrong, a copy has none of the spliced texts.
        if gx_state::mutant::on("copy-drops-spliced-texts") {
            return Ok(());
        }
        // On the stack the copy is a new object of its slot (CR 400.7).
        let now = ObjRef {
            incarnation: gx_state::zone::next_incarnation(copy.incarnation),
            ..copy
        };
        for ev in splice::rows(g, orig, now).into_iter().flatten() {
            self.stage(ev, pc)?;
        }
        Ok(())
    }

    /// Stages the objects paid for the original that its text refers to, and the cards exiled for its cost, as the
    /// copy's too: a copy
    /// refers to the objects that paid for the original (CR 707.10). With no room for them all
    /// (`paid_object::room`) none is, counted in `unlinked`: they are no choices for the copy.
    pub(super) fn stage_paid_objects<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        copy: ObjRef,
        orig: ObjRef,
        pc: u16,
    ) -> Result<(), ExecError> {
        // On the stack the copy is a new object of its slot (CR 400.7).
        let now = ObjRef {
            incarnation: gx_state::zone::next_incarnation(copy.incarnation),
            ..copy
        };
        let r = g.regions();
        // Engine point (CR 707.10): wrong, a copy refers to none of them.
        let of = (!gx_state::mutant::on("copy-forgets-a-paid-object")).then_some(orig.to_u32());
        let links = (&*r.links, &*r.links_free);
        let paid = || {
            of.into_iter()
                .flat_map(|o| paid_object::rows(r.links, r.links_free, o))
        };
        let rows = || {
            paid()
                .map(|x| paid_object::row(now.to_u32(), x, 0))
                .chain(cost_link::copied(r.slots, links, orig, now))
                .chain(cost_link::copied_convoke(links, orig, now))
        };
        let n = rows().count();
        if n == 0 {
            return Ok(());
        }
        let staged = self.work.staged.iter().take(self.staged);
        let ahead = staged.filter(|e| e.kind == K::LinkSet as u8).count();
        if !paid_object::room(&r, ahead + n) {
            self.unlinked = self.unlinked.saturating_add(1);
            return Ok(());
        }
        for ev in rows() {
            self.stage(ev, pc)?;
        }
        Ok(())
    }
}
