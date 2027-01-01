//! [`cond::SPELL_TARGETS`](gx_prog::spell::cond::SPELL_TARGETS): "a spell
//! that targets this creature" (CR 115.9b, 603.2), tested as the event that
//! names the cast spell occurs (`CastCommitted`, CR 601.2i), after its
//! targets were chosen (CR 601.2c).
//!
//! Cost: one read of the stack object's targets run (at most 255 entries) and
//! one filter test per target object; nothing for a player target.

use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::{EmitStore, Event, EventKind, stack_word};
use gx_state::store::{self, ObjRef};
use gx_view::chars;
use gx_view::derive::{Program, View};

/// Whether the stack object `ev` names has at least one target object
/// passing `f`, each read on its `chars` entry as it is now. A player target
/// (a value below `SEAT_LIMIT`) passes only with `player`; an object no longer in the
/// game never passes. With `only` (CR 707.10d: "targets only a single"), every
/// target must be one same object, which must pass: a second, different
/// target (or a player) fails the test. The walk ends at the first target that
/// passes and is `enough`.
pub(super) fn any<G: EmitStore + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    (f, cx): (&pf::Filter, &FilterCx),
    ev: &Event,
    (only, player): (bool, bool),
    mut enough: impl FnMut(u32) -> bool,
) -> bool {
    let r = g.regions();
    // CR 602.2: an activated ability is the event's other object, beside its source.
    let act = ev.event_kind() == Some(EventKind::Act);
    let of = if act { ev.b } else { ev.a };
    let Some((first, n)) = store::resolve(r.slots, ObjRef::from_u32(of))
        .and_then(|si| r.slots.get(usize::from(si)))
        .and_then(|s| stack_word::run(s.targets_at))
    else {
        return false;
    };
    // An entry no target was written to (an "X target" run word's own place, an "up
    // to" target left unchosen) is no target (CR 601.2c); the run word's picks follow.
    let ts = (first..first + n)
        .filter_map(|e| r.targets.get(e).map(|t| t.to_u32()))
        .filter(|&t| t != stack_word::UNCHOSEN);
    let first_target = ts.clone().next();
    if only && ts.clone().any(|t| Some(t) != first_target) {
        return false;
    }
    ts.take(if only { 1 } else { n }).any(|t| {
        if t < crate::exec::SEAT_LIMIT {
            return player;
        }
        let Some(si) = store::resolve(r.slots, ObjRef::from_u32(t)) else {
            return false;
        };
        let slot = r.slots.get(usize::from(si));
        let passes = chars::get(v, usize::from(si)).is_some_and(|e| {
            let mut c = chars::candidate(prog, &e, t, f, slot);
            crate::facts::fill_turn_history(&mut c, f, &r, usize::from(si));
            pf::test(f, &c, cx)
        });
        passes && enough(t)
    })
}
