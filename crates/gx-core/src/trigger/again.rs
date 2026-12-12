//! `gx-core::trigger::again`: an ability that triggers an additional time
//! (CR 603.2d).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").
//! The observe step repeats each match it keeps [`extra`] more times, reading
//! the permanent as the observing phase does: before the batch for a look-back
//! match (CR 603.10a), after it otherwise. Rows add, never multiply. One flag
//! read per observed batch while no face carries the ability.

use super::observe::Seen;
use super::{Match, Matches, TrigError, slot_of};
use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::EmitStore;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::{self, status};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, Source};
use gx_view::trig_index::{ABILITY_RECORD, flags};

/// The most extra-trigger abilities one face lists.
const MAX_ROWS: u8 = 8;

/// Pushes match `m` of entry `e` once more for each additional trigger
/// ([`extra`]); a damage row is not read yet (its causes follow).
#[cold]
#[inline(never)]
pub(super) fn repeat<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    (e, at): (&TrigEntry, &Seen<'_>),
    m: Match,
    out: &mut Matches,
) -> Result<(), TrigError> {
    for _ in 0..extra(g, d, prog, e, at) {
        out.push(m)?;
    }
    Ok(())
}

/// How many additional times entry `e` triggers for the event at `at`
/// (CR 603.2d). Delayed, reflexive, once-only and once-each-turn entries get
/// none: 603.2d names triggers of an ability, and 603.2h limits the ability
/// itself.
pub(super) fn extra<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> usize {
    if e.flags & (flags::DELAYED | flags::ONCE | flags::ONCE_EACH_TURN | flags::STATE) != 0
        || e.ability & ABILITY_RECORD != 0
        || gx_state::mutant::on("extra-triggers-once-only")
    {
        return 0;
    }
    let v = d.view();
    let Some(src_si) = slot_of(g, e.source) else {
        return 0;
    };
    let Some(src) = chars::get(&v, src_si) else {
        return 0;
    };
    let copies = chars::copies(v.ce_orders);
    let segment = |g: &mut G, j: usize| {
        let f = g.facts();
        zone::segment(f.order, f.zones, f.index, zone::battlefield(f.n))
            .get(j)
            .copied()
    };
    let mut count = 0usize;
    for j in 0.. {
        let Some(si) = segment(g, j) else {
            break;
        };
        let si = usize::from(si);
        let Some((card, face, you)) = ({
            let r = g.regions();
            r.slots.get(si).and_then(|slot| {
                let live = slot.status & (status::PHASED_OUT | status::FACE_DOWN) == 0;
                let ch = chars::get(&v, si)?;
                (live && ch.flags & ch_flag::LOST_ALL == 0)
                    .then(|| chars::ability_face(prog, copies, slot, v.chars, si))
                    .flatten()
                    .map(|(c, f)| (c, f, ch.controller()))
            })
        }) else {
            continue;
        };
        for k in 0..MAX_ROWS {
            let Some(a) = prog.trigger_again(card, face, k) else {
                break;
            };
            let slot_src = g.regions().slots.get(src_si);
            let c = chars::candidate(prog, &src, e.source, &a.sources, slot_src);
            let cx = FilterCx {
                controller: you,
                ..FilterCx::default()
            };
            if !pf::test(&a.sources, &c, &cx) {
                continue;
            }
            // "Triggers an additional time" with no cause hears every event the
            // trigger did; with a cause, only that one. Engine point (CR 603.2d):
            // the cause is not read.
            let cause_ok = a.cause.is_none_or(|c| {
                gx_state::mutant::on("extra-trigger-ignores-cause")
                    || super::program::cause_ok(g, d, prog, &c, e, at, you)
            });
            if cause_ok {
                count += 1;
            }
        }
    }
    // Engine point (CR 603.2d): the extra triggers multiply instead of adding.
    if count > 1 && gx_state::mutant::on("extra-triggers-multiply") {
        return count * count;
    }
    count
}
