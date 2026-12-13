//! More keyword mechanics that expand into a triggered ability the compiler
//! already takes (02 "Keyword expansion"): evolve (CR 702.100a), and in
//! [`returns`] undying (CR 702.93a) and persist (CR 702.79a). Each
//! wrong-compile branch sits behind `gx_front::toggle` for the scenario
//! mutants (`cr_compile_kw2a`). [`suspend`] (CR 702.62a) is a parameterised
//! keyword the engine runs, and so are
//! [`foretell`] (CR 702.143a) and plot (CR 702.170a, `foretell::mana`).

use crate::json::Value;
use crate::lower::{Refusal, null};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

pub mod foretell;
pub mod returns;
pub mod suspend;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 7] = [
    "Evolve", "Undying", "Persist", "Modular", "Suspend", "Foretell", "Plot",
];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    let refused = || format!("engine:mechanic {name}");
    let unit = ["cost", "filter", "amount"].iter().all(|k| null(x.get(k)));
    Some(match name {
        "Evolve" if unit => Ok(evolve()),
        "Undying" if unit => Ok(returns::undying()),
        "Persist" if unit => Ok(returns::persist()),
        "Evolve" | "Undying" | "Persist" => Err(refused()),
        "Suspend" => suspend::lower(x).ok_or_else(refused),
        "Foretell" => foretell::lower(x).ok_or_else(refused),
        // CR 702.170a: "Plot [cost]", a mana cost (`gx-compile::mech::plot`).
        "Plot" => foretell::mana(x)
            .map(|m| Ability::Keyword(gx_ir::keyword::Keyword::Plot(m)))
            .ok_or_else(refused),
        _ => return None,
    })
}

/// "That creature's" characteristic: the one-member event group, read from
/// its held image when it has left (CR 603.2, 608.2h).
fn that(p: Prop) -> Num {
    Num::Expr(Box::new(Expr::Sum(p, ObjSet::EventGroup)))
}

/// A characteristic of `o`, as it is now or as it last existed (CR 608.2h).
fn of(p: Prop, o: ObjRef) -> Num {
    Num::Expr(Box::new(Expr::Of(p, o)))
}

/// CR 702.100a: evolve is "Whenever a creature you control enters, if that
/// creature's power is greater than this creature's power and/or that
/// creature's toughness is greater than this creature's toughness, put a
/// +1/+1 counter on this creature." The intervening "if" (CR 603.4) is the
/// trigger event's own test when the creature enters, and tested again on
/// resolution with the entering creature as it last existed when it has left
/// (CR 608.2h). At the event a noncreature source has no power or toughness
/// to exceed (CR 702.100c, `gx-core::trigger::operand`); on resolution both
/// objects must still be creatures, as a noncreature has no size to compare.
/// The wrong compiles drop the toughness half, or the resolution test.
fn evolve() -> Ability {
    let both = !toggle::on("evolve-power-only");
    let mut bigger = vec![Filter::Compare(
        Prop::Power,
        Cmp::Gt,
        of(Prop::Power, ObjRef::Source),
    )];
    let mut still = vec![Cond::Compare(
        that(Prop::Power),
        Cmp::Gt,
        of(Prop::Power, ObjRef::Source),
    )];
    if both {
        bigger.push(Filter::Compare(
            Prop::Toughness,
            Cmp::Gt,
            of(Prop::Toughness, ObjRef::Source),
        ));
        still.push(Cond::Compare(
            that(Prop::Toughness),
            Cmp::Gt,
            of(Prop::Toughness, ObjRef::Source),
        ));
    }
    let counter = Effect::AddCounters {
        on: ObjSet::One(ObjRef::Source),
        counter: Counter::PlusOne,
        // The wrong compile puts two counters (CR 702.100a).
        count: Num::Fixed(1 + i32::from(toggle::on("evolve-two-counters"))),
    };
    let no_if = toggle::on("evolve-if-dropped");
    let effect = if no_if || toggle::on("evolve-no-resolution-test") {
        counter
    } else {
        Effect::If {
            cond: Cond::All(vec![
                Cond::Is(ObjRef::Source, Filter::Type(CardType::Creature)),
                Cond::Any(still),
            ]),
            then: vec![counter],
            otherwise: Vec::new(),
        }
    };
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::AllOf(if no_if {
                vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                ]
            } else {
                vec![
                    Filter::Type(CardType::Creature),
                    Filter::Controller(Relation::You),
                    Filter::AnyOf(bigger),
                ]
            }),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![effect],
            ..Default::default()
        },
    }
}

pub mod modular;

#[cfg(test)]
mod tests {
    use super::*;

    /// CR 702.100c, 603.4: the resolution re-test also asks that the evolving
    /// permanent is still a creature; a noncreature has no size to compare.
    #[test]
    fn evolve_resolution_retest_requires_a_creature_source() {
        let Ability::Triggered { body, .. } = evolve() else {
            panic!("evolve lowers to a triggered ability");
        };
        let [
            Effect::If {
                cond: Cond::All(all),
                ..
            },
        ] = body.effects.as_slice()
        else {
            panic!("the counter sits under the resolution test");
        };
        assert!(all.contains(&Cond::Is(ObjRef::Source, Filter::Type(CardType::Creature))));
    }
}
