//! `gx-core::control::cast::origin::top_permit::grant`: the keyword a
//! permission lets a spell cast from the top of the library carry onto the
//! permanent it becomes, until end of turn (CR 611.2c, 400.7, 702.10).
//!
//! The cast is listed in its own mode ([`super::TOP_GRANT`], operand mode
//! [`super::TOP`] with face nibble [`FACE`]) when a granting rule passes the
//! card, so the way the spell was cast, not the permission's later state,
//! decides: the stack object's `cast_as` is the mark. [`entering`] runs
//! as such a creature spell resolves into a permanent and emits one `CeAdd`
//! until end of turn (`dur::END_OF_TURN`, as `trigger::keyword::pt_mod` does)
//! of the built-in haste routine, scoped to the object the move makes
//! (CR 400.7), so the effect ends with the turn through the effect clock.
//!
//! Cost: one comparison per resolved permanent spell.

use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, status};
use gx_view::ce::BUILTIN_RIOT_HASTE_ROUTINE;
use gx_view::ce::part::layer;

use super::TOP_GRANT;
use crate::control::{Ctx, GameStore, StepError};

/// The face nibble of a granting top cast's operand (the printed face is 0).
pub(in crate::control::cast) const FACE: u8 = 1;

/// Emits the haste effect of the creature spell in slot `si`, object `o`,
/// moving to `dest`, when it was cast in the granting mode; nothing for any
/// other spell.
pub(in crate::control) fn entering<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    dest: u8,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() || gx_state::mutant::on("top-haste-ignored") {
        return Ok(());
    }
    let r = cx.g.regions();
    let Some(s) = si.and_then(|i| r.slots.get(i).copied()) else {
        return Ok(());
    };
    let creature = prog.face(s.card, s.face).types & crate::control::combat::ty::CREATURE != 0;
    // The wrong engine (scoped point `TopGrantIgnoresMode`) grants it to every
    // spell cast from the top.
    let mode = s.cast_as == TOP_GRANT
        || (s.cast_as == super::TOP && gx_state::mutant::on("top-grant-ignores-mode"));
    if dest != zone::battlefield(r.n)
        || !mode
        || !creature
        || s.status & (status::TOKEN | status::COPY) != 0
    {
        return Ok(());
    }
    let k = {
        let r = cx.g.regions();
        (0..r.ce.len()).find(|&k| {
            r.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
        })
    };
    // A full record pool grants nothing.
    let Some(k) = k else { return Ok(()) };
    // CR 400.7: the permanent the move makes.
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    }
    .to_u32();
    let mut rec = CeRecord {
        src: me,
        until: 0,
        scope: me,
        routine: BUILTIN_RIOT_HASTE_ROUTINE,
        part: 0,
        layer: layer::L6,
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    rec.set_controller(s.controller());
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::CeAdd, b).with_c(k as u32), &words)?;
    Ok(())
}
