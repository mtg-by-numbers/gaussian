//! `gx-compile::replace::entering`: the rows of an effect that changes what enters (CR 614.1c, 614.1d,
//! 614.12), said by a permanent or by an effect for a time ([`gx_ir::enter::Changed`]).
//!
//! Each is one row on the entering move, its filter tested on the object as it would exist on the
//! battlefield. Where the object comes from is the row's qualifier, a fact of the move.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ProgFilters, ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use crate::routine::m1p::zonerepl::{ENTER, opponent_creature};
use gx_ir::enter::{Came, Changed, Entering};
use gx_ir::filter::Filter;

/// The row of `x`.
pub(super) fn def(x: &Changed, pf: &mut ProgFilters<'_>) -> Result<ReplDef, Refusal> {
    let (objects, card) = match (&x.objects, x.came) {
        (Filter::AllOf(ps), Came::Uncast) => {
            let mut ps = ps.clone();
            let n = ps.len();
            ps.retain(|p| *p != Filter::Not(Box::new(Filter::Token)));
            let card = ps.len() < n;
            (Filter::AllOf(ps), card)
        }
        (f, _) => (f.clone(), false),
    };
    let affected = match &objects {
        f if opponent_creature(f) => filter::ENTERING_OPPONENT_CREATURE,
        Filter::Any => filter::ANY,
        f => {
            reads(f)?;
            pf.code(f)?
        }
    };
    Ok(ReplDef {
        kind: kind::ZONE_MOVE,
        zq: ENTER,
        qualifier: match (x.came, card) {
            (Came::Anywhere, _) => qual::ANY,
            (Came::Uncast, false) => qual::UNCAST,
            (Came::Uncast, true) => qual::UNCAST_CARD,
            // Wrong compile (scenario mutant `FromAnywhereForFromExile`): it comes from any zone.
            (Came::FromExile, _) if crate::toggle::on("from-exile-is-from-anywhere") => qual::ANY,
            (Came::FromExile, _) => qual::FROM_EXILE,
        },
        class: if matches!(x.to, Entering::UnderYou) {
            class::CONTROL
        } else {
            class::OTHER
        },
        flags: 0,
        routine: match x.to {
            Entering::Tapped => routine::code(routine::ZONE_REPL, routine::TAPPED),
            Entering::Untapped => routine::code(routine::ZONE_REPL, routine::UNTAPPED),
            Entering::Shuffled => routine::code(routine::ZONE_REPL, routine::SHUFFLED),
            Entering::Attacking => routine::code(routine::ZONE_REPL, routine::ATTACKING),
            Entering::Exiled => routine::code(routine::REDIRECT, routine::ZONE_EXILE),
            Entering::UnderYou => routine::code(routine::ZONE_REPL, routine::UNDER_YOU),
            Entering::With(k, n) => routine::enters_with(crate::routine::counter::of(k, pf.st)?, n)
                .ok_or("engine:entering counter number")?,
        },
        affected,
        source: filter::ANY,
    })
}

/// Refuses a filter that reads what an object about to enter does not have yet
/// (a token's status, counters, tapped or combat state, history); the engine
/// builds only its types, colours, subtypes, mana value, controller and owner (CR 614.12).
pub(crate) fn reads(f: &Filter) -> Result<(), Refusal> {
    match f {
        Filter::Any
        | Filter::Type(_)
        | Filter::Subtype(_)
        | Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        | Filter::Controller(_)
        | Filter::Owner(_)
        | Filter::ChosenQuality(_)
        | Filter::SameObject(_) => Ok(()),
        Filter::AllOf(ps) | Filter::AnyOf(ps) => ps.iter().try_for_each(reads),
        Filter::Not(p) => reads(p),
        _ => Err("engine:zonerepl entering filter reads".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replace::row;
    use gx_ir::filter::{CardType, Relation};

    #[test]
    fn enters_tapped_any_compiles() {
        let (mut out, mut rows) = (Vec::new(), Vec::new());
        let st = crate::filter::Subtypes::default();
        let mut pf = ProgFilters::new(&st, &mut rows);
        row(
            &Changed::plain(Filter::Any, Entering::Tapped),
            &mut out,
            &mut pf,
        )
        .expect("compiles");
        let [d] = out.as_slice() else {
            panic!("one row")
        };
        assert_eq!(
            (d.kind, d.zq, d.affected, d.source),
            (kind::ZONE_MOVE, ENTER, filter::ANY, filter::ANY)
        );
        assert_eq!(
            d.routine,
            routine::code(routine::ZONE_REPL, routine::TAPPED)
        );
    }

    #[test]
    fn enters_untapped_over_a_filter_is_a_program_row() {
        let (mut out, mut rows) = (Vec::new(), Vec::new());
        let st = crate::filter::Subtypes::default();
        let mut pf = ProgFilters::new(&st, &mut rows);
        let lands = Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Controller(Relation::You),
        ]);
        row(
            &Changed::plain(lands, Entering::Untapped),
            &mut out,
            &mut pf,
        )
        .expect("compiles");
        let [d] = out.as_slice() else {
            panic!("one row")
        };
        assert_eq!(
            d.routine,
            routine::code(routine::ZONE_REPL, routine::UNTAPPED)
        );
        assert_ne!(
            d.routine,
            routine::code(routine::ZONE_REPL, routine::TAPPED)
        );
        // A row of the card's filters (bit 15 of the code), never a fixed relation.
        assert_ne!(d.affected & 0x8000, 0);
    }
}
