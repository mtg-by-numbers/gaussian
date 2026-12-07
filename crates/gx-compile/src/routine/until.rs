//! `gx-compile::routine::until`: "exile [an object] until this leaves the
//! battlefield" (CR 610.3, 610.3a, 610.3b, 610.3c).
//!
//! The IR states it as `Move(One(o), Exile)` at effect `k`, then
//! `ReturnAfter { objects: Moved(k), until: Source }`. The move compiles here,
//! all of it, because its guard comes first:
//!
//! ```text
//! BASE_PT rA, ctx.self, #0      ; the source's chars: dead once it left
//! ADD rA, rA, #1
//! JUMP_IF rA, #+2
//! JUMP #end                     ; CR 610.3a, 610.3b: it left, nothing moves
//! LOAD rT, o                    ; the moving copy (CR 608.2h)
//! EXILE rT
//! TEST rA, #in-exile, rT        ; moved to exile (no target, or a
//! JUMP_IF_NOT rA, #end          ; replacement sent it elsewhere: no return)
//! LINK rT, #UNTIL_RETURN
//! DELAY #UNTIL_RETURN, #SELF, #once|ZoneMove
//! end:
//! ```
//!
//! `DELAY` takes the link row as the record's named object (`gx-core::exec::
//! delay`), so the record returns that object when the source moves (CR
//! 610.3); the engine's routine [`ROUTINE`] puts it onto the battlefield
//! under its owner's control, together with the event's other returns
//! (`gx-core::control::trigger::until`, CR 610.3d). The `ReturnAfter` itself
//! then emits nothing ([`returned`]). Any other moved set, a batch, or a
//! return that no exile before it serves refuses `compile:return after`.
//!
//! The source test reads `BASE_PT`, which has no last-known fallback, so a
//! departed source leaves its register dead (`ADD` keeps it dead and `JUMP_IF`
//! reads it as 0), as the scenario `until` words do.

use super::{Compiled, Text, m1p};
use crate::filter::Refusal;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};

/// The engine's "until" return routine (`gx-core::marks::routine::UNTIL_RETURN`).
pub const ROUTINE: u16 = 0x7F3C;
/// The delayed record's subject filter: the ability's own source
/// (`gx-view::trig_index::filter::SELF`).
pub const SELF: u16 = 8;
/// The delayed record's key: a `ZoneMove` (kind 0, `gx-state::event::
/// EventKind::ZoneMove`) of the subject, once (bit 7, CR 603.7b).
pub const KEY: u16 = 1 << 7;

/// The refusal of a return this compile cannot serve.
const REFUSED: &str = "compile:return after";

/// Bit `k` set: effect `k` is an exile a later `ReturnAfter { Moved(k),
/// until: Source }` returns.
pub(super) fn mask(b: &Body) -> u8 {
    b.effects.iter().fold(0, |m, e| match e {
        Effect::ReturnAfter {
            objects: ObjSet::Moved(k),
            until: ObjRef::Source,
        } => m | 1u8.checked_shl(u32::from(*k)).unwrap_or(0),
        _ => m,
    })
}

/// Compiles the exile at effect `t.this_way.at` that a later return reads.
pub(super) fn exile(
    s: &ObjSet,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // M1P-17: the same exile and link, returned at the next end step.
    let end = t.this_way.ends();
    let refused = || {
        if end {
            m1p::delayed::refused()
        } else {
            REFUSED.into()
        }
    };
    let (ObjSet::One(o), Destination::Exile) = (s, d) else {
        return Err(refused());
    };
    if t.batched || matches!(o, ObjRef::Source) {
        return Err(refused());
    }
    let o = super::resolve_obj(*o, t)?;
    let in_exile = super::filter_ref_regs(c, &Filter::Zone(Zone::Exile), t)?;
    let a = t.reg()?;
    let m = t.reg()?;
    // Test-only wrong compile: the exile ignores that the source has left.
    let left = if end || crate::toggle::on("until-exile-unguarded") {
        None
    } else {
        t.lines.push(format!("BASE_PT r{a}, ctx.self, #0"));
        t.lines.push(format!("ADD r{a}, r{a}, #1"));
        let at = t.pc();
        t.lines.push(format!("JUMP_IF r{a}, #{}", at + 2));
        t.lines.push(String::new());
        Some(at + 1)
    };
    t.lines.push(format!("LOAD r{m}, {o}"));
    t.lines.push(format!("EXILE r{m}"));
    t.lines.push(format!("TEST r{a}, {in_exile}, r{m}"));
    let missing = t.pc();
    t.lines.push(String::new());
    if end {
        m1p::delayed::record(m, t);
    } else if !crate::toggle::on("until-return-dropped") {
        // Test-only wrong compile: the exile is never undone.
        t.lines.push(format!("LINK r{m}, #{ROUTINE}"));
        t.lines.push(format!("DELAY #{ROUTINE}, #{SELF}, #{KEY}"));
    }
    let after = t.pc();
    for (at, line) in [
        (left, format!("JUMP #{after}")),
        (Some(missing), format!("JUMP_IF_NOT r{a}, #{after}")),
    ] {
        if let Some(l) = at.and_then(|at| t.lines.get_mut(at)) {
            *l = line;
        }
    }
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// `ReturnAfter { objects, until }`: nothing more when [`exile`] compiled
/// the move it names; a refusal otherwise.
pub(super) fn returned(objects: &ObjSet, until: ObjRef, t: &Text<'_>) -> Result<(), Refusal> {
    match (objects, until) {
        (ObjSet::Moved(k), ObjRef::Source)
            if t.this_way.returned & 1u8.checked_shl(u32::from(*k)).unwrap_or(0) != 0 =>
        {
            Ok(())
        }
        _ => Err(REFUSED.into()),
    }
}
