//! What the observation states over the staged base: a battlefield permanent's observed power,
//! toughness and keywords. The staged base already counts the printed card, counters,
//! attachments and statics; the rest is a resolved effect the wire does not name (a pump, a
//! keyword granted or lost), so for a card the program knows the difference is staged as an
//! until-end-of-turn effect (CR 611.2a, 613.1f, 613.4c, 514.2), never as a base: cleanup ends
//! it and a fork keeps it. A stubbed card has no known base: its size difference goes into a
//! stub base of its own, so a static or an attachment the stub base already reflects is not
//! counted twice once cleanup has passed.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::{BTreeMap, BTreeSet};

use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, emit, record_to_words};
use gx_state::event::{EmitDerived, EmitStore, Event, EventKind, facet};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::ce::BUILTIN_MOD_PT_ROUTINE;
use gx_view::ce::part::{Program, layer};
use gx_view::chars;
use gx_view::derive::Buffer;

use crate::sbagent::msg::{Observation, PermanentRec};
use crate::shadow::ShadowProgram;
use crate::shadow::stage::{WIRE_KWS, counter_keywords, wire_keyword_bit};

type Bufs<'a> = (&'a mut n4::Store, &'a mut n4::Derived, &'a mut Scratch);

/// What [`stage_observed`] staged.
#[derive(Default)]
pub(super) struct Observed {
    /// Permanents it changed.
    pub changed: u32,
    /// Observed keyword changes no routine can stage (a quality the wire leaves out, as for
    /// ward or protection): counted, not lossy.
    pub unstaged: u32,
    /// Reasons it could not stage a change (no free record, a failed pull).
    pub lossy: Vec<String>,
}

/// Each face-up battlefield permanent of `obs` on the staged board, with its `chars`.
fn each_perm<'o>(
    g: &n4::Store,
    d: &n4::Derived,
    obs: &'o Observation,
    v2_to_obj: &BTreeMap<String, ObjRef>,
) -> Vec<(&'o PermanentRec, ObjRef, ChEntry)> {
    let bf = zone::battlefield(n4::N);
    let mut out = Vec::new();
    for perm in obs.players.iter().flat_map(|p| &p.battlefield) {
        let Some(&obj) = v2_to_obj.get(&perm.obj.object_id) else {
            continue;
        };
        let si = usize::from(obj.slot);
        if perm.obj.face_down || g.slots.get(si).is_none_or(|s| s.zone != bf) {
            continue;
        }
        if let Some(ch) = chars::get(&d.view(), si) {
            out.push((perm, obj, ch));
        }
    }
    out
}

/// The observed size of `perm` less `ch`'s, if the wire states one: the target is held to
/// what `chars` can carry, so the difference fits two records.
fn size_delta(perm: &PermanentRec, ch: &ChEntry) -> Option<(i32, i32)> {
    let w = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
    let (p, t) = (w(perm.obj.power?), w(perm.obj.toughness?));
    Some((p - i32::from(ch.power), t - i32::from(ch.toughness))).filter(|&d| d != (0, 0))
}

/// Gives each stubbed permanent whose observed size differs from `chars` a stub of its own
/// whose base takes the difference (the old stub is left to its other objects). `known` holds
/// the stubs whose base is known (a token copy of a known card): they keep theirs. Returns the
/// stubs it pushed, as `(from, to)`.
pub(super) fn fold_stub_sizes(
    (g, d, x): Bufs<'_>,
    prog: &mut ShadowProgram,
    obs: &Observation,
    v2_to_obj: &BTreeMap<String, ObjRef>,
    known: &BTreeSet<u16>,
) -> Vec<(u16, u16)> {
    if chars::pull(&*g, d, &*prog, x).is_err() {
        return Vec::new();
    }
    let mut pushed: BTreeMap<(u16, (i32, i32)), u16> = BTreeMap::new();
    for (perm, obj, ch) in each_perm(g, d, obs, v2_to_obj) {
        let card = g.slots[usize::from(obj.slot)].card;
        let Some(delta) = size_delta(perm, &ch) else {
            continue;
        };
        if card < prog.stub_base() || known.contains(&card) {
            continue;
        }
        let id = *pushed.entry((card, delta)).or_insert_with(|| {
            let mut f = prog.face(card, 0);
            let w =
                |b: i16, v: i32| (i32::from(b) + v).clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            (f.power, f.toughness) = (w(f.power, delta.0), w(f.toughness, delta.1));
            let subs = prog.subtypes(card, 0);
            let id = prog.push_stub(f);
            prog.set_stub_subtypes(id, subs);
            id
        });
        g.regions().slots[usize::from(obj.slot)].card = id;
        // A row written outside `emit` marks its own slot, or the next pull keeps its old base.
        d.regions()
            .set_dirty_slot(usize::from(obj.slot), facet::ALL);
    }
    d.regions().bump(facet::ALL);
    pushed
        .into_iter()
        .map(|((from, _), to)| (from, to))
        .collect()
}

/// Stages each observed size difference and each keyword the wire and `chars` disagree on
/// (bits 0 to 18, the ones the wire states) as until-end-of-turn `CeAdd`s, then re-pulls
/// `chars`. A permanent the wire gives no size still gets its keywords.
pub(super) fn stage_observed(
    (g, d, x): Bufs<'_>,
    prog: &ShadowProgram,
    obs: &Observation,
    v2_to_obj: &BTreeMap<String, ObjRef>,
) -> Observed {
    let mut out = Observed::default();
    if chars::pull(&*g, d, prog, x).is_err() {
        out.lossy.push("observed_pull".into());
        return out;
    }
    let mut adds = Vec::new();
    for (perm, obj, ch) in each_perm(g, d, obs, v2_to_obj) {
        let wire = perm.obj.keywords.iter().filter_map(|k| wire_keyword_bit(k));
        let wire = wire.fold(0u64, |m, b| m | 1 << b);
        let has = chars::keywords(&ch);
        // A keyword counter the wire states grants its keyword even where the keyword list
        // leaves it out: that is not a loss.
        let ctr = counter_keywords(&perm.counters);
        let (gain, lose) = (wire & !has, has & !wire & !ctr & WIRE_KWS);
        let delta = size_delta(perm, &ch).unwrap_or((0, 0));
        if delta != (0, 0) || gain | lose != 0 {
            adds.push((
                obj,
                g.slots[usize::from(obj.slot)].controller(),
                delta,
                (gain, lose),
            ));
        }
    }
    for (obj, ctl, (mut dp, mut dt), (gain, lose)) in adds {
        out.changed += 1;
        // A record's registers are i16: a larger change takes a second record.
        while (dp, dt) != (0, 0) {
            let w = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            let (p, t) = (w(dp), w(dt));
            let rt = (BUILTIN_MOD_PT_ROUTINE, layer::L7C);
            if let Err(e) = add_ce(g, d, (obj, ctl), rt, [p, t, 0]) {
                out.lossy.push(e);
                break;
            }
            (dp, dt) = (dp - i32::from(p), dt - i32::from(t));
        }
        for b in (0..64).filter(|&b| (gain | lose) >> b & 1 != 0) {
            let rt = if gain >> b & 1 != 0 {
                prog.kw_grant_routine(b)
            } else {
                prog.kw_remove_routine(b)
            };
            let Some(rt) = rt else {
                out.unstaged += 1;
                continue;
            };
            if let Err(e) = add_ce(g, d, (obj, ctl), (rt, layer::L6), [0; 3]) {
                out.lossy.push(e);
            }
        }
    }
    d.regions().bump(facet::ALL);
    if chars::pull(&*g, d, prog, x).is_err() {
        out.lossy.push("observed_pull".into());
    }
    out
}

/// One until-end-of-turn record of `routine` part 0 on `obj` (a layer-7c `(p, t)` from its
/// registers, as a keyword pump stages it, or a keyword grant or removal).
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
