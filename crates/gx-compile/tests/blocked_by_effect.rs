//! "Target creature can't be blocked by [blockers] this turn" from a
//! resolving effect (CR 509.1b, 611.2a): the effect part is a marked rules
//! part and its blocker filter rides with it as a combat check the program
//! serves by (routine, part). A set recipient and the opposite direction
//! ("target creature can't block this creature") keep a named refusal.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Prop, Zone};
use gx_ir::rule::Rule;
use gx_ir::value::{Cmp, Value};
use gx_prog::combat::Kind;
use gx_prog::filter::{atom, cmp};

fn small() -> Filter {
    Filter::Compare(Prop::Power, Cmp::Le, Value::Fixed(2))
}

fn card(on: Recipient, changes: Vec<Change>) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration: Duration::EndOfTurn,
                changes,
                on,
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn compile(on: Recipient, changes: Vec<Change>) -> Result<Row, String> {
    layout::compile(&card(on, changes), &Subtypes::default())
}

#[test]
fn a_blocked_by_effect_compiles_to_a_marked_part_with_its_check() {
    let row = compile(
        Recipient::Target(0),
        vec![Change::Rule(Box::new(Rule::BlockedBy(small())))],
    )
    .expect("a blocked-by effect compiles");
    let part = &row.effects.spell[0][0];
    let c = part.block.as_deref().expect("the part carries its check");
    assert_eq!(c.kind, Kind::CantBeBlockedBy);
    assert!(c.who.is_any());
    let a = &c.by.atoms[0];
    assert_eq!((a.kind, a.cmp, a.value), (atom::POWER, cmp::LE, 2));
}

#[test]
fn an_except_by_effect_is_one_negated_filter() {
    let not = Filter::Not(Box::new(Filter::AnyOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Subtype("Wall".into()),
    ])));
    let row = compile(
        Recipient::Target(0),
        vec![Change::Rule(Box::new(Rule::BlockedBy(not)))],
    )
    .expect("an except-by effect compiles");
    assert!(row.effects.spell[0][0].block.is_some());
}

#[test]
fn a_set_recipient_and_the_other_direction_keep_a_named_refusal() {
    let set = Recipient::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    let e = compile(set, vec![Change::Rule(Box::new(Rule::BlockedBy(small())))])
        .expect_err("a set refuses");
    assert_eq!(e, "engine:blocked by effect set");
    let row = compile(
        Recipient::Target(0),
        vec![Change::Rule(Box::new(Rule::CantBlockMatching(
            Filter::SameObject(ObjRef::Source),
        )))],
    )
    .expect("target can't block source compiles");
    let c = row.effects.spell[0][0]
        .block
        .as_deref()
        .expect("carries check");
    assert_eq!((c.kind, c.pips[0]), (Kind::CantBeBlockedBy, 1));
    let e = compile(
        Recipient::Target(0),
        vec![Change::Rule(Box::new(Rule::CantBlockMatching(small())))],
    )
    .expect_err("filtered cant block refuses");
    assert_eq!(e, "engine:cant block by effect");
}

/// CR 611.2c: an effect on its own source names one object, as a target does.
#[test]
fn an_effect_on_its_source_carries_the_same_check() {
    let on = Recipient::Objects(ObjSet::One(ObjRef::Source));
    let row = compile(on, vec![Change::Rule(Box::new(Rule::BlockedBy(small())))])
        .expect("one object compiles");
    assert!(row.effects.spell[0][0].block.is_some());
}

/// CR 509.1a, 611.2a: "can block an additional creature this turn" is a count on the one object
/// the effect names; a set refuses by name.
#[test]
fn a_block_count_effect_is_a_check_on_one_object() {
    let row = compile(
        Recipient::Target(0),
        vec![Change::Rule(Box::new(Rule::BlockExtra(2)))],
    )
    .expect("compiles");
    let c = row.effects.spell[0][0]
        .block
        .as_deref()
        .expect("the part carries its check");
    assert_eq!((c.kind, c.pips[0]), (Kind::BlockExtra, 2));
    let set = Recipient::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    let e =
        compile(set, vec![Change::Rule(Box::new(Rule::BlockExtra(1)))]).expect_err("a set refuses");
    assert_eq!(e, "engine:block extra effect set");
}
