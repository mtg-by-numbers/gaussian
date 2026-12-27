//! `gx-core::trigger::keyword::pt_mod`: resolving the `+1/+1` of exalted
//! (CR 702.83a) and the `-1/-1` of flanking (CR 702.25a) as one layer-7c
//! `CeAdd` until end of turn.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md),
//! [06-layers.md](../../../../docs/hld/06-layers.md).

use gx_state::event::emit::{
    RECORD_WORDS, ability_group, ce_flag, dur, record_to_words, stack_word,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::layer;
use gx_view::chars;
use gx_view::derive::{Buffer, Source};

use super::super::TrigError;
use crate::exec::Exec;

/// Resolves an exalted (`+1/+1`) or flanking (`-1/-1`) trigger by emitting one
/// `CeAdd` with [`gx_view::ce::BUILTIN_MOD_PT_ROUTINE`] (`layer::L7C`,
/// `dur::EOT`) scoped to the trigger's subject, member 0 of its one-member
/// event group, if still on the battlefield. The effect's source is the
/// trigger's (`stack_source`, the permanent with the keyword, CR 113.7), which
/// need not still be there (CR 113.7a).
pub(crate) fn resolve<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    si: usize,
    dp: i16,
    dt: i16,
) -> Result<(), TrigError> {
    let (source, ctl) = match g.regions().slots.get(si) {
        Some(s) => (s.stack_source, s.controller()),
        None => return Ok(()),
    };
    let at = {
        let r = g.regions();
        ability_group(r.slots, r.choices, si).map(|(at, _)| at)
    };
    let Some(target) = at
        .and_then(stack_word::run)
        .and_then(|(first, _)| Exec::group_member_at(g, first))
        .map(|o| o.to_u32())
    else {
        return Ok(());
    };
    add_pt::<J, L, G>(g, d, log, (source, ctl, target), (dp, dt))
}

/// Resolves an enlist trigger (CR 702.154a): one `CeAdd` of `+X/+0` until end
/// of turn (layer 7c) scoped to `stack_source`, the attacker, if it is still
/// on the battlefield. X is the power the group's member, the creature tapped
/// for enlist, has now, or had as it left the battlefield (CR 608.2h); below 0 it is 0 (CR 107.1b).
pub(crate) fn resolve_enlist<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    si: usize,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let (source, ctl) = match g.regions().slots.get(si) {
        Some(s) => (s.stack_source, s.controller()),
        None => return Ok(()),
    };
    let at = {
        let r = g.regions();
        ability_group(r.slots, r.choices, si).map(|(at, _)| at)
    };
    let Some((at, member)) = at.and_then(|at| {
        let (first, _) = stack_word::run(at)?;
        Some((at, Exec::group_member_at(g, first)?))
    }) else {
        return Ok(());
    };
    let live = {
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        store::resolve(r.slots, member)
            .filter(|&ti| {
                r.slots
                    .get(usize::from(ti))
                    .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0)
            })
            .and_then(|ti| chars::power(&d.view(), usize::from(ti)))
    };
    // Engine point (CR 608.2h): wrong, a creature that has left gives no power.
    let x = live.or_else(|| {
        crate::act::lki::group_lki_row(g, at, member.to_u32())
            .filter(|_| !gx_state::mutant::on("enlisted-gone-gives-no-power"))
            .map(|l| chars::from_bytes(&l.chars_copy).power)
    });
    match x {
        // Engine point (CR 107.1b): wrong, a power below 0 lowers the attacker's.
        Some(x) if x < 0 && !gx_state::mutant::on("enlist-power-below-zero") => Ok(()),
        Some(x) => add_pt::<J, L, G>(g, d, log, (source, ctl, source), (x, 0)),
        None => Ok(()),
    }
}

/// Emits the `CeAdd` of `(dp, dt)` on `target` for `(source, ctl, target)`
/// when `target` is on the battlefield.
fn add_pt<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (source, ctl, target): (u32, u8, u32),
    (dp, dt): (i16, i16),
) -> Result<(), TrigError> {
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
        src: source,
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
