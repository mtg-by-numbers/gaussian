//! `gx-core::trigger::becomes_target`: "whenever a permanent becomes the
//! target of a spell or ability" (CR 603.2, 115.1, 601.2c, 602.2b, 603.3d).
//!
//! No event of the catalogue says that an object was targeted, so the
//! targeting stack object's commit stages one `Act` row per distinct object
//! target, with the controller of the spell or ability in `seat`, and observes
//! it as one closing batch ([`super::observe_batch`], as ward's own pends
//! are). The rows are never emitted: each trigger that matches carries the
//! seat as its event player (D-M5), so "that player" survives the spell or
//! ability leaving the stack (CR 603.10, 608.2h). Design:
//! [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").

use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};

use crate::control::{Ctx, GameStore, StepError};

/// The `Act` row of object `target` becoming the target of stack object
/// `stack_obj` controlled by `caster`.
fn row(target: u32, stack_obj: u32, caster: u8) -> Event {
    Event::new(K::Act, 0)
        .with_a(target)
        .with_b(stack_obj)
        .with_seat(caster)
        .with_cause(act_kind::BECOMES_TARGET)
}

/// Observes every distinct object that stack object `stack_obj`, controlled by
/// `caster`, targets (CR 603.2c: one trigger per object), once it is put on the
/// stack with its targets chosen. Costs nothing for a stack object with no
/// object target.
#[inline(never)]
pub fn on_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    let mut rows = [Event::ZERO; 8];
    let mut n = 0usize;
    {
        let r = cx.g.regions();
        let Some(si) = store::resolve(r.slots, stack_obj) else {
            return Ok(());
        };
        let Some((first, count)) = r
            .slots
            .get(usize::from(si))
            .and_then(|s| gx_state::event::emit::stack_word::run(s.targets_at))
        else {
            return Ok(());
        };
        for i in 0..count.min(8) {
            let Some(v) = r.targets.get(first + i).map(|o| o.to_u32()) else {
                continue;
            };
            let seen = rows.get(..n).is_some_and(|rs| rs.iter().any(|e| e.a == v));
            if v >= crate::exec::SEAT_LIMIT
                && !seen
                && let Some(dst) = rows.get_mut(n)
            {
                *dst = row(v, stack_obj.to_u32(), caster);
                n += 1;
                // Engine point (CR 603.2c): only the first object is heard.
                if gx_state::mutant::on("becomes-target-first-only") {
                    break;
                }
            }
        }
    }

    if n == 0 {
        return Ok(());
    }
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let env = &mut *cx.env;
    super::observe_batch::<J, L, G>(
        cx.g,
        cx.d,
        cx.log,
        &mut env.derive,
        rows.get(..n).unwrap_or(&[]),
    )
    .map_err(super::step_error)
}

/// An object's targets are chosen and it is on the stack (CR 601.2c, 602.2b,
/// 603.3d): ward triggers (CR 702.21a), then the objects that became a target
/// ([`on_targets`]).
pub fn targeted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    super::keyword::ward_on_targets(cx, stack_obj, caster)?;
    on_targets(cx, stack_obj, caster)
}
