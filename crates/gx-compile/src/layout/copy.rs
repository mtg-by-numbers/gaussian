//! `gx-compile::layout::copy`: layer 1a copiable-value changes (CR 707.2,
//! 613.1a, 613.2a).
//!
//! One effect's copy change becomes a value read as the effect is made and a
//! layer-1a part that applies it: [`line`] emits `COPY_VALUE r6, <object>`
//! (the object's copiable values, into two registers: `CopyVal`, 11) just
//! before the effect's `ADD_EFFECT`, and [`copy_of`] is the part, whose `p`
//! and `t` name those two registers (`from_regs`, 02 "Op catalogue", CR
//! 611.2d). A copy on the battlefield is then the `Op::Copy` part of the
//! walk (`gx-view::chars`), which is the view's 1a; a face-down member keeps
//! its profile and 1b applies after it (CR 708.10).
//!
//! The value is the object's as the effect begins, so a later change to the
//! original does not reach the copy (CR 707.2b through the `CopyVal`
//! reference, 613.2a).
//!
//! Shipped: one copy change per effect, on a target, the source or a set. A
//! second copy change refuses `shape:two copy changes`; a static copy is a
//! refusal in `crate::statics` (a walk part has no `COPY_VALUE`).

use crate::filter::Refusal;
use crate::routine::Text;
use crate::statics::Op;
use gx_ir::continuous::Continuous;
use gx_ir::filter::ObjRef;
use gx_ir::tokens::CopyExcept;
use gx_prog::op::REGS;

/// The registers a copy change's `CopyVal` is held in when its `ADD_EFFECT`
/// runs (CR 611.2d): the last two, so a target register (`r0` to `r5`) is
/// never overwritten.
pub const COPY_REGS: (u8, u8) = (REGS as u8 - 2, REGS as u8 - 1);

/// The layer-1a part of `Change::CopyOf` (CR 707.2, 613.1a, 613.2a): it reads
/// the `CopyVal` [`line`] left in [`COPY_REGS`] when the effect was made.
pub(crate) fn copy_of() -> Result<Op, Refusal> {
    Ok(Op::Copy {
        p: COPY_REGS.0,
        t: COPY_REGS.1,
    })
}

/// The object one effect copies, refusing a second copy change: one
/// `COPY_VALUE` fills the registers [`copy_of`]'s part reads.
pub(crate) fn one(x: &Continuous) -> Result<Option<(ObjRef, &CopyExcept)>, Refusal> {
    let mut found = None;
    for c in &x.changes {
        if let gx_ir::change::Change::CopyOf(of, except) = c {
            if found.is_some() {
                return Err("shape:two copy changes".into());
            }
            found = Some((*of, &**except));
        }
    }
    Ok(found)
}

/// Emits the `COPY_VALUE` of `x`'s copy change, if it has one: the copiable
/// values of its object, taken as the effect begins (CR 707.2, 707.2b,
/// 611.2d).
pub(crate) fn line(
    x: &Continuous,
    c: &mut crate::routine::Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Some((of, except)) = one(x)? else {
        return Ok(());
    };
    let (p, q) = COPY_REGS;
    if c.targets > p {
        return Err("engine:effect copy registers".into());
    }
    let except = if except.is_empty() {
        0
    } else {
        // The abilities it gives take the place of the effect table past this effect's own.
        crate::routine::m1p::copytok::template(except, 1, c, t)?
    };
    c.regs = c.regs.max(q + 1);
    let read =
        |t: &mut Text<'_>, obj: &str| t.lines.push(format!("COPY_VALUE r{p}, {obj}, #{except}"));
    let of = if crate::toggle::on("picked-copy-is-source") && matches!(of, ObjRef::Moved(_)) {
        ObjRef::Source
    } else {
        of
    };
    let obj = match of {
        ObjRef::Target(_) | ObjRef::Paid(_) => crate::routine::m1p::copytok::copied_operand(of, t)?,
        // CR 603.2, 608.2h: the event's object, as it last existed once it has left.
        ObjRef::EventSubject => {
            return crate::routine::evmember::each(c, t, |_, t, member| {
                read(t, member);
                Ok(())
            });
        }
        of => crate::effects::object_operand(&of, t)?,
    };
    read(t, &obj);
    Ok(())
}
