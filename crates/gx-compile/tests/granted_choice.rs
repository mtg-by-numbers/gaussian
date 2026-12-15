//! A static that gives its objects an "as it enters" choice (CR 113.10, 613.1f,
//! 614.1c): riot and read ahead compile to one entry grant on the
//! granter's face, not a layer part; a form the grant record cannot carry
//! refuses by name. Invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::enter::{Choose, Entry};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_prog::enter::grant_flags as gf;

fn gives(filter: Filter, payloads: Vec<Ability>, cond: Option<StaticCond>) -> Card {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    };
    let changes = payloads
        .into_iter()
        .map(|a| Change::GrantAbility(Box::new(a)))
        .collect();
    Card {
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::Objects(set),
            changes,
            cond,
        })],
        ..Card::default()
    }
}

fn choose(c: Choose) -> Ability {
    let entry = Entry {
        choose: Some(c),
        ..Entry::default()
    };
    Ability::Enter(Box::new(entry))
}

/// "<atoms> you control", as the front end shapes it.
fn yours(atoms: Vec<Filter>) -> Filter {
    let mut all = atoms;
    all.push(Filter::Controller(Relation::You));
    Filter::AllOf(vec![Filter::Permanent, Filter::AllOf(all)])
}

fn grant_of(f: Filter, a: Ability, st: &Subtypes) -> gx_prog::enter::Grant {
    let r = compile(&gives(f, vec![a], None), st).expect("compiles");
    assert!(r.statics.is_empty(), "no layer part");
    r.enter.grants[0]
}

/// CR 702.136a, 702.98a, 702.155a, 111.1: each choice is one grant; "other"
/// over the granter adds no test, "aren't tokens" is a flag.
#[test]
fn each_granted_choice_is_one_entry_grant() {
    let st = Subtypes::default();
    let not_token = Filter::Not(Box::new(Filter::Token));
    let g = grant_of(yours(vec![Filter::Type(CardType::Creature), not_token]), choose(Choose::Riot), &st);
    assert_eq!(g.flags, gf::RIOT | gf::NONTOKEN);
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let dogs = yours(vec![Filter::Subtype("Dog".into()), other]);
    let g = grant_of(dogs, choose(Choose::Riot), &st);
    assert_eq!((g.flags, g.subtype), (gf::RIOT, st.id("Dog").expect("id")));
    let sagas = yours(vec![Filter::Subtype("Saga".into())]);
    let g = grant_of(sagas, Ability::Keyword(Keyword::ReadAhead), &st);
    assert_eq!(g.flags, gf::READ_AHEAD);
}

/// A condition, an opponent's or any seat's objects and a third grant refuse by name.
#[test]
fn forms_the_record_cannot_carry_refuse_by_name() {
    let st = Subtypes::default();
    let riot = || vec![choose(Choose::Riot)];
    let any = Filter::AllOf(vec![Filter::Type(CardType::Creature)]);
    let cond = Some(StaticCond::Monarch);
    let e = compile(&gives(yours(vec![]), riot(), cond), &st).expect_err("conditional");
    assert_eq!(e, "engine:entry grant");
    let e = compile(&gives(any, riot(), None), &st).expect_err("any seat");
    assert_eq!(e, "engine:entry grant");
    let three = vec![choose(Choose::Riot), choose(Choose::Riot), Ability::Keyword(Keyword::ReadAhead)];
    let e = compile(&gives(yours(vec![]), three, None), &st).expect_err("three");
    assert_eq!(e, "engine:entry grants");
}

/// CR 702.136b: each instance of riot works separately, so two grants of riot
/// are two entry grants (the engine asks once for each), never one.
#[test]
fn two_grants_of_riot_are_two_entry_grants() {
    let st = Subtypes::default();
    let two = vec![choose(Choose::Riot), choose(Choose::Riot)];
    let r = compile(&gives(yours(vec![]), two, None), &st).expect("compiles");
    let riot: Vec<u8> = r.enter.grants.iter().map(|g| g.flags).collect();
    assert_eq!(riot, vec![gf::RIOT, gf::RIOT]);
}

/// CR 702.98a, 611.3a, 613.1f: a granted unleash is the entry grant and the
/// bar on blocking, a combat check of the granter's face; riot and read ahead
/// add no check.
#[test]
fn a_granted_unleash_adds_the_bar_on_blocking_and_the_others_do_not() {
    let st = Subtypes::default();
    let dogs = yours(vec![Filter::Subtype("Dog".into())]);
    let r = compile(&gives(dogs.clone(), vec![choose(Choose::Unleash)], None), &st).expect("compiles");
    assert_eq!(r.enter.grants[0].flags, gf::UNLEASH);
    assert_eq!(r.combat.len(), 1, "one bar");
    let r = compile(&gives(dogs, vec![choose(Choose::Riot)], None), &st).expect("compiles");
    assert!(r.combat.is_empty());
}
