//! `gx-compile::routine::targets::history`: the conditions that test a
//! target's this-turn history ("if it was dealt damage this turn", CR 120.3).
//!
//! The history is a bit of the object's facts word, which a move clears
//! (CR 400.7) and which a target's last known information does not keep, so a
//! test after the body moved the target reads false (CR 608.2h). The tests
//! the body makes of a target it moves are listed here, as the test reads
//! them, and `counters_on::pre_test` makes them before the first effect.

use super::{Body, Cond, Filter, ObjRef, Seen, effects, filter, note_info, obj_ref};

/// The `(target, filter)` pairs the body's conditions test with a this-turn
/// history filter, once each, as the test reads them: a negated one is the
/// filter's `Not`.
pub(in crate::routine) fn tests(b: &Body) -> Vec<(u8, Filter)> {
    let mut seen = Seen::default();
    effects(&b.effects, &mut seen);
    seen.history
}

/// Whether `f` reads an object's this-turn history (entered, attacked, was
/// dealt or dealt damage).
fn reads(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(reads),
        Filter::Not(x) => reads(x),
        _ => matches!(
            f,
            Filter::EnteredThisTurn
                | Filter::WasDealtDamageThisTurn
                | Filter::AttackedThisTurn
                | Filter::ThisTurn(_)
                | Filter::DealtDamageThisTurn
                | Filter::ActivatedThisTurn
                | Filter::ArrivedThisTurn(_)
        ),
    }
}

/// Notes a test of target `i` by `f` when `f` reads this-turn history.
pub(super) fn note(i: u8, f: &Filter, seen: &mut Seen) {
    if reads(f) && !seen.history.iter().any(|(j, g)| *j == i && g == f) {
        seen.history.push((i, f.clone()));
    }
}

/// `Not(Is(Target(i), f))`: read as the test of `Not(f)`.
pub(super) fn not_is(x: &Cond, seen: &mut Seen) {
    if let Cond::Is(o, f) = x {
        obj_ref(*o, seen);
        if let ObjRef::Target(i) = *o {
            note_info(i, seen);
            note(i, &Filter::Not(Box::new(f.clone())), seen);
        }
        filter(f, seen);
    }
}
