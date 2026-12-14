//! [`cond::SPELL_TARGETS`](gx_prog::spell::cond::SPELL_TARGETS): "a spell
//! that targets this creature" (CR 115.9b, 603.2), tested as the event that
//! names the cast spell occurs (`CastCommitted`, CR 601.2i), after its
//! targets were chosen (CR 601.2c).
//!
//! Cost: one read of the stack object's targets run (at most 8 entries) and
//! one filter test per target object; nothing for a player target.

use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::{EmitStore, Event, stack_word};
use gx_state::store::{self, ObjRef};
use gx_view::chars;
use gx_view::derive::{Program, View};

/// Whether the stack object `ev` names has at least one target object
/// passing `f`, each read on its `chars` entry as it is now. A player target
/// (a value below `SEAT_LIMIT`) never passes; an object no longer in the
/// game never passes. With `only` (CR 707.10d: "targets only a single"), every
/// target must be one same object, which must pass: a second, different
/// target (or a player) fails the test.
pub(super) fn any<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    f: &pf::Filter,
    cx: &FilterCx,
    ev: &Event,
    only: bool,
) -> bool {
    let r = g.regions();
    let Some((first, n)) = store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .and_then(|s| stack_word::run(s.targets_at))
    else {
        return false;
    };
    let n = n.min(8);
    let first_target = r.targets.get(first).map(|t| t.to_u32());
    if only && (0..n).any(|i| r.targets.get(first + i).map(|t| t.to_u32()) != first_target) {
        return false;
    }
    (0..if only { n.min(1) } else { n }).any(|i| {
        let Some(t) = r.targets.get(first + i).map(|t| t.to_u32()) else {
            return false;
        };
        if t < crate::exec::SEAT_LIMIT {
            return false;
        }
        let Some(si) = store::resolve(r.slots, ObjRef::from_u32(t)) else {
            return false;
        };
        let slot = r.slots.get(usize::from(si));
        chars::get(v, usize::from(si)).is_some_and(|e| {
            let mut c = chars::candidate(prog, &e, t, f, slot);
            crate::facts::fill_turn_history(&mut c, f, &r, usize::from(si));
            pf::test(f, &c, cx)
        })
    })
}
