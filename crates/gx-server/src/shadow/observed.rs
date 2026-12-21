//! What the observation states over the staged base: a battlefield permanent's observed power,
//! toughness and keywords. The staged base already counts the printed card, counters,
//! attachments and statics; the rest is a resolved effect the wire does not name (a pump, a
//! keyword grant), so the difference is staged as an until-end-of-turn effect (CR 611.2a,
//! 613.1f, 613.4c, 514.2), never as a base: cleanup ends it and a fork keeps it.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::BTreeMap;

use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, emit, record_to_words};
use gx_state::event::{EmitDerived, Event, EventKind, facet};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::ce::BUILTIN_MOD_PT_ROUTINE;
use gx_view::ce::part::layer;
use gx_view::chars;
use gx_view::derive::Buffer;

use crate::sbagent::msg::Observation;
use crate::shadow::ShadowProgram;
use crate::shadow::stage::keyword_bit;

/// Stages each observed size difference and each observed keyword `chars` lacks as
/// until-end-of-turn `CeAdd`s, then re-pulls `chars`. Returns the permanents it changed,
/// and the reasons it could not.
pub(super) fn stage_observed(
    (g, d, x): (&mut n4::Store, &mut n4::Derived, &mut Scratch),
    prog: &ShadowProgram,
    obs: &Observation,
    v2_to_obj: &BTreeMap<String, ObjRef>,
) -> (u32, Vec<String>) {
    let (mut changed, mut lossy) = (0, Vec::new());
    if chars::pull(&*g, d, prog, x).is_err() {
        return (0, vec!["observed_size_pull".into()]);
    }
    let bf = zone::battlefield(n4::N);
    let mut adds = Vec::new();
    for perm in obs.players.iter().flat_map(|p| &p.battlefield) {
        let (Some(p), Some(t)) = (perm.obj.power, perm.obj.toughness) else {
            continue;
        };
        let Some(&obj) = v2_to_obj.get(&perm.obj.object_id) else {
            continue;
        };
        let si = usize::from(obj.slot);
        if perm.obj.face_down || g.slots.get(si).is_none_or(|s| s.zone != bf) {
            continue;
        }
        let Some(ch) = chars::get(&d.view(), si) else {
            continue;
        };
        let (dp, dt) = (p - i32::from(ch.power), t - i32::from(ch.toughness));
        let kws = perm.obj.keywords.iter().filter_map(|k| keyword_bit(k));
        let lacks = kws.fold(0u64, |m, b| m | 1 << b) & !chars::keywords(&ch);
        if (dp, dt) != (0, 0) || lacks != 0 {
            adds.push((obj, g.slots[si].controller(), (dp, dt), lacks));
        }
    }
    for (obj, ctl, (mut dp, mut dt), lacks) in adds {
        changed += 1;
        // A record's registers are i16: a larger change takes more than one record.
        while (dp, dt) != (0, 0) {
            let w = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            let (p, t) = (w(dp), w(dt));
            if let Err(e) = add_ce(
                g,
                d,
                (obj, ctl),
                (BUILTIN_MOD_PT_ROUTINE, layer::L7C),
                [p, t, 0],
            ) {
                lossy.push(e);
                break;
            }
            (dp, dt) = (dp - i32::from(p), dt - i32::from(t));
        }
        for b in (0..48).filter(|&b| lacks >> b & 1 != 0) {
            let Some(rt) = prog.kw_grant_routine(b) else {
                lossy.push("observed_keyword_ungranted".into());
                continue;
            };
            if let Err(e) = add_ce(g, d, (obj, ctl), (rt, layer::L6), [0; 3]) {
                lossy.push(e);
            }
        }
    }
    d.regions().bump(facet::ALL);
    if chars::pull(&*g, d, prog, x).is_err() {
        lossy.push("observed_size_pull".into());
    }
    (changed, lossy)
}

/// One until-end-of-turn record of `routine` part 0 on `obj` (a layer-7c `(p, t)` from its
/// registers, as a keyword pump stages it, or a keyword grant).
fn add_ce(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    (obj, ctl): (ObjRef, u8),
    (routine, layer): (u16, u8),
    regs: [i16; 3],
) -> Result<(), String> {
    let k = (0..g.ce.len())
        .find(|&k| {
            g.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
        })
        .ok_or("observed_ce_full")?;
    let mut rec = CeRecord {
        src: obj.to_u32(),
        scope: obj.to_u32(),
        routine,
        layer,
        dur_kind: dur::END_OF_TURN,
        regs,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let ev = Event::new(EventKind::CeAdd, 0).with_c(k as u32);
    emit::<NoJournal, (), n4::Store>(g, d, &mut (), &ev, &words)
        .map(|_| ())
        .map_err(|e| format!("observed_ce:{e:?}"))
}
