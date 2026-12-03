//! `gx-core::trigger::keyword::pt_mod`: resolving the `+1/+1` of exalted
//! (CR 702.83a) and the `-1/-1` of flanking (CR 702.25a) as one layer-7c
//! `CeAdd` until end of turn.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md),
//! [06-layers.md](../../../../docs/hld/06-layers.md).

use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::layer;
use gx_view::derive::Source;

use super::super::TrigError;

/// Resolves an exalted (`+1/+1`) or flanking (`-1/-1`) trigger by emitting one
/// `CeAdd` with [`gx_view::ce::BUILTIN_MOD_PT_ROUTINE`] (`layer::L7C`,
/// `dur::EOT`) scoped to `obj.stack_source` if still on the battlefield.
pub(crate) fn resolve<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    si: usize,
    dp: i16,
    dt: i16,
) -> Result<(), TrigError> {
    let (target, ctl) = match g.regions().slots.get(si) {
        Some(s) => (s.stack_source, s.controller()),
        None => return Ok(()),
    };
    let on_bf = {
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        store::resolve(r.slots, ObjRef::from_u32(target))
            .and_then(|ti| r.slots.get(usize::from(ti)))
            .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0)
    };
    if !on_bf {
        return Ok(());
    }
    let k = {
        let r = g.regions();
        (0..r.ce.len()).find(|&k| {
            r.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
        })
    };
    let Some(k) = k else {
        return Err(TrigError::Full);
    };
    let mut rec = CeRecord {
        src: target,
        until: 0,
        scope: target,
        routine: gx_view::ce::BUILTIN_MOD_PT_ROUTINE,
        part: 0,
        layer: layer::L7C,
        dur_kind: dur::END_OF_TURN,
        regs: [dp, dt, 0],
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let batch = next_batch(g)?;
    emit::<J, L, G>(
        g,
        d,
        log,
        &Event::new(K::CeAdd, batch).with_c(k as u32),
        &words,
    )?;
    Ok(())
}
