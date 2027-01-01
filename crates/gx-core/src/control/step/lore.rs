//! `gx-core::control::step::lore`: the precombat-main turn-based action that
//! puts a lore counter on each of the active seat's Sagas (CR 715.3c,
//! 703.4f).
//!
//! No stack and one event batch, proposed through `act` so replacements
//! apply (CR 614) and the chapter abilities the counters reach trigger.
//! Cost: one program flag test per precombat main phase when no face has a
//! chapter ability.

use gx_state::event::emit::NOT_BY_EFFECT;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::{counter, saga};

use super::{Ctx, GameStore, StepError, entry, propose, stage};

/// CR 715.3c, 703.4f: one lore counter on each battlefield, phased-in Saga
/// seat `a` controls that has a chapter ability and has not lost all
/// abilities (CR 715.2d, 613.1f), proposed as one batch.
#[cold]
#[inline(never)]
pub(super) fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_sagas() || gx_state::mutant::on("lore-step-adds-nothing") {
        return Ok(());
    }
    let bf = zone::battlefield(cx.layout_seats());
    cx.pull(ViewId::Chars)?;
    let mut n = 0;
    let mut i = 0;
    while let Some((o, st, _, _)) = entry(cx.g, bf, i) {
        i += 1;
        if st & status::PHASED_OUT != 0 {
            continue;
        }
        let v = cx.d.view();
        let Some(e) = chars::get(&v, usize::from(o.slot)) else {
            continue;
        };
        let r = cx.g.regions();
        let patches = &*r.patches;
        let Some(s) = r.slots.get(usize::from(o.slot)) else {
            continue;
        };
        let theirs =
            usize::from(e.controller()) != a && !gx_state::mutant::on("lore-step-any-controller");
        let chaptered = saga::final_of(prog, (&v, patches), (s, usize::from(o.slot)), &e) != 0
            || gx_state::mutant::on("lore-step-ignores-chapter-test");
        // Engine point (CR 715.1a): a Saga that is also a creature gets no lore counter.
        let creature = gx_state::mutant::on("creature-saga-no-lore-counter")
            && chars::types(&e) & gx_view::trig_index::TYPE_CREATURE != 0;
        if theirs || !chaptered || creature {
            continue;
        }
        // CR 703.4f, 715.3c: the active player puts a lore counter (a wrong engine puts a +1/+1 counter).
        let kind = if gx_state::mutant::on("lore-step-puts-plus-one") {
            counter::PLUS_ONE
        } else {
            counter::LORE
        };
        let ev = Event::new(K::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(1 << 8 | u32::from(kind))
            .with_cause(NOT_BY_EFFECT)
            .with_seat(a as u8);
        stage(cx, n, ev)?;
        n += 1;
    }
    propose(cx, f, n)?;
    Ok(())
}
