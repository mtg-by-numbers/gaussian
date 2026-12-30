//! `gx-core::trigger::program::given_cascade`: whether the spell just cast was given cascade, for a
//! trigger that hears "a spell with cascade" (CR 702.85a, 113.10).
//!
//! An ability or an effect that gives cascade to the spells a player casts is a cast row of its own,
//! marked [`this::GIVES_CASCADE`], as cascade does nothing but trigger on that cast. So the spell has
//! cascade when such a row hears its cast, whether the row triggers first or last. The signature says
//! only what the face prints. No giver asks for cascade itself, so the walk is never nested.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use crate::trigger::observe::{self, Seen};
use gx_prog::filter as pf;
use gx_prog::spell::{On, Trigger, this};
use gx_state::event::emit::EmitStore;
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::ce::part::Program;
use gx_view::chars::kw;
use gx_view::derive::{Buffer, Source};
use gx_view::trig_index::{self, ABILITY_RECORD, flags};

/// Cascade in a candidate's signature.
const BIT: u128 = (kw::CASCADE as u128) << pf::sig::KEYWORDS;

/// [`BIT`] when the cast row `t` asks for cascade and the spell whose cast is `at` was given it, else 0.
pub(super) fn bits<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &Trigger<'_>,
    at: &Seen<'_>,
) -> u128 {
    let mut clauses = t.filter.clauses.iter().take(usize::from(t.filter.n));
    if t.on == On::Cast && clauses.any(|c| c.mask & BIT != 0) && heard(g, d, prog, at) {
        BIT
    } else {
        0
    }
}

/// Whether a row that gives cascade hears the cast `at`.
#[cold]
#[inline(never)]
fn heard<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    at: &Seen<'_>,
) -> bool {
    // Engine point (CR 113.10): only a spell that prints cascade has it.
    if gx_state::mutant::on("given-cascade-unheard") {
        return false;
    }
    let Ok(idx) = trig_index::read(d) else {
        return false;
    };
    let Some(set) = observe::candidates(g, &idx, at.ev, at.from) else {
        return false;
    };
    let gives = |e: &TrigEntry| {
        let row = prog.trigger_by_routine(e.ability & !ABILITY_RECORD);
        row.is_some_and(|t| {
            t.on == On::Cast
                && t.this & this::GIVES_CASCADE != 0
                && (t.this & this::SPELL_SOURCE != 0
                    || t.this & this::RELATION_MASK == this::SOURCE)
        })
    };
    crate::trigger::bits(&set).any(|i| {
        let e = idx.entry(i);
        if e.flags & flags::LOOK_BACK != 0 || !gives(&e) {
            return false;
        }
        let ctl = observe::controller_of(g, d, &e);
        observe::subject_ok(g, d, prog, &e, at, ctl)
    })
}
