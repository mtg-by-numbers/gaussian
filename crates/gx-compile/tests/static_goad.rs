//! A static "is goaded" (CR 701.15b) compiles to the part `MUST_ATTACK` and a
//! combat check of kind `GoadedBySource` over the same scope; a condition
//! refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::rule;
use gx_compile::statics::{self, Op};
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjSet, Zone};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_prog::combat::{Check, Kind, Scope as CheckScope};

fn goaded(scope: Scope, cond: Option<StaticCond>) -> Result<(Vec<Op>, Vec<Check>), String> {
    let s = StaticAbility { scope, changes: vec![Change::Rule(Box::new(Rule::Goad))], cond };
    let mut combat = Vec::new();
    let r = statics::row(&s, &Subtypes::default(), &mut combat)?;
    Ok((r.parts.iter().map(|p| p.op).collect(), combat))
}

/// The enchanted creature: the requirement and the check, both of it.
#[test]
fn an_attached_static_is_a_part_and_a_check() {
    let (parts, checks) = goaded(Scope::Attached, None).unwrap();
    assert_eq!(parts, vec![Op::Rule(rule::MUST_ATTACK)]);
    assert_eq!((checks[0].kind, checks[0].scope), (Kind::GoadedBySource, CheckScope::Attached));
}

/// Every creature of a subtype: the check's `who` names it. A condition refuses.
#[test]
fn a_battlefield_set_is_every_creature_that_passes_who() {
    let set = ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: Filter::Subtype("Goblin".into()) };
    let (_, checks) = goaded(Scope::Objects(set), None).unwrap();
    assert_eq!(checks[0].scope, CheckScope::AllCreatures);
    assert_ne!(checks[0].who, gx_prog::filter::Filter::ANY);
    assert_eq!(
        goaded(Scope::Attached, Some(StaticCond::Monarch)).err(),
        Some("engine:goad condition".to_owned())
    );
}
