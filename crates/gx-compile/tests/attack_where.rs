//! Attack restrictions that name a defender compile to combat checks
//! (CR 508.1c, 802.3a): `CantAttackYou` over the static's scope with
//! `OR_PLANESWALKERS` when it covers planeswalkers, `CantAttackUnless` with
//! the permanent filter as `by`; neither is a layer part.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::combat::{Check, Kind, Scope as CheckScope, flags};

fn row(scope: Scope, rule: Rule) -> Result<Vec<Check>, String> {
    let s = StaticAbility {
        scope,
        changes: vec![Change::Rule(Box::new(rule))],
        cond: None,
    };
    let mut combat = Vec::new();
    statics::row(&s, &Subtypes::default(), &mut combat).map(|_| combat)
}

#[test]
fn can_t_attack_you_is_a_check_of_the_source() {
    let c = row(Scope::This, Rule::CantAttackYou { what: gx_ir::rule::Attacked::Player, owner: false }).unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::CantAttackYou);
    assert_eq!(c[0].scope, CheckScope::SelfOnly);
    assert_eq!(c[0].flags & flags::OR_PLANESWALKERS, 0);
}

#[test]
fn the_planeswalker_form_sets_its_flag_and_an_attached_scope_holds() {
    let c = row(Scope::Attached, Rule::CantAttackYou { what: gx_ir::rule::Attacked::PlayerOrPlaneswalkers, owner: false }).unwrap();
    assert_eq!(c[0].scope, CheckScope::Attached);
    assert_eq!(c[0].flags & flags::OR_PLANESWALKERS, flags::OR_PLANESWALKERS);
}

#[test]
fn unless_carries_the_permanent_filter() {
    let f = Filter::Subtype("Island".into());
    let c = row(
        Scope::Objects(ObjSet::One(ObjRef::Source)),
        Rule::CantAttackUnless(f),
    )
    .unwrap();
    assert_eq!(c[0].kind, Kind::CantAttackUnless);
    assert_ne!(c[0].by, gx_prog::filter::Filter::ANY);
}

#[test]
fn a_condition_no_flag_serves_refuses() {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Rule(Box::new(Rule::CantAttackYou { what: gx_ir::rule::Attacked::Player, owner: false }))],
        cond: Some(gx_ir::statics::StaticCond::Monarch),
    };
    assert_eq!(
        statics::row(&s, &Subtypes::default(), &mut Vec::new()),
        Err("engine:attack where condition".into())
    );
}

/// An effect that keeps a player's creatures from attacking its controller compiles to a check about the
/// creatures of the players the effect is about, not of the seat that made it (CR 508.1c, 611.2c).
#[test]
fn an_effect_on_attacks_is_about_the_creatures_of_its_players() {
    let rule = Rule::CantAttackYou {
        what: gx_ir::rule::Attacked::Player,
        owner: false,
    };
    let c = gx_compile::combat::attack_where_effect(&rule, &Subtypes::default()).unwrap();
    assert_eq!(c.kind, Kind::CantAttackYou);
    assert_eq!(c.scope, CheckScope::ThatPlayers);
    assert_ne!(c.flags & flags::OR_PLANESWALKERS, flags::OR_PLANESWALKERS);
}

/// The same ban on everyone's creatures names them itself, by the effect's own live set, and holds no player
/// (CR 508.1c, 611.2c).
#[test]
fn an_effect_on_all_attacks_names_the_creatures_of_its_live_set() {
    use gx_ir::filter::{CardType, Zone};
    let rule = Rule::CantAttackYou {
        what: gx_ir::rule::Attacked::Player,
        owner: false,
    };
    let on = |filter| ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    };
    let of = |f| gx_compile::combat::attack_where_live(&rule, &on(f), &Subtypes::default());
    let c = of(Filter::Type(CardType::Creature)).unwrap();
    assert_eq!((c.kind, c.scope), (Kind::CantAttackYou, CheckScope::AllCreatures));
    assert_eq!(c.flags & flags::OR_PLANESWALKERS, 0);
    let yours = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(gx_ir::filter::Relation::You),
    ]);
    assert!(of(yours).is_err());
}
