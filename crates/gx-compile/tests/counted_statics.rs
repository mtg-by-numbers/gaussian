//! Static parts whose count reads graveyards (CR 613.4c, 613.4a, 107.1a): a
//! pump of one count on both sides compiles to the layer-7c counted part
//! (`Op::ModPtCount`) with the count's `arg`, and a characteristic-defining
//! size that is a battlefield count plus a graveyard count of one quality
//! compiles to the layer-7a part (`Op::SetPtCount`) with `COUNT_PLUS_YARD`.
//! Every other computed amount keeps `engine:static amount`, and a count the
//! walk cannot read in both zones keeps `engine:cda count`. Hand-built IR.

gx_alloc::install!();

use gx_compile::cda::{COUNT_HAND, COUNT_PLUS_YARD, COUNT_YARD, REL_OPPONENT, REL_YOU};
use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_compile::statics::{Op, PartRow, Scope, row};
use gx_ir::arith::Expr;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value;

/// The subtype id the table numbers for `name`.
fn subtype(name: &str) -> u16 {
    Subtypes::default().id(name).expect("a subtype id")
}

/// A count of the battlefields' cards in graveyards (every player's).
fn graveyards(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::All),
        filter,
    }
}

/// A count of the battlefield.
fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

/// The one layer part a static of IR scope `sc` and change `c` compiles to.
fn part(sc: IrScope, c: Change) -> Result<PartRow, String> {
    let s = StaticAbility {
        scope: sc,
        changes: vec![c],
        cond: None,
    };
    let row = row(&s, &Subtypes::default(), &mut Vec::new())?;
    let [p] = row.parts.as_slice() else {
        panic!("expected one part, got {}", row.parts.len());
    };
    Ok(*p)
}

/// The compiled scope "only the source itself" (CR 611.3a).
fn self_scope() -> Scope {
    Scope {
        self_only: true,
        ..Scope::default()
    }
}

/// A pump of the same count on both sides (CR 613.4c).
fn counted_pump(set: ObjSet) -> Change {
    Change::PumpExpr {
        power: Value::Count(Box::new(set.clone())),
        toughness: Value::Count(Box::new(set)),
    }
}

/// A characteristic-defining change to a counted base size (CR 604.3a).
fn counted_size(size: Value) -> Change {
    Change::Cda(Box::new(Cda {
        change: CdaChange::SetBasePtCount(size),
        cda: true,
    }))
}

#[test]
fn a_pump_per_creature_card_in_the_opponents_graveyards_compiles() {
    // CR 613.4c: "this gets +1/+1 for each creature card in your opponents'
    // graveyards".
    let set = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::Opponents(PlayerRef::You)),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
    };
    assert_eq!(
        part(IrScope::This, counted_pump(set)),
        Ok(PartRow {
            op: Op::ModPtCount(u64::from(CREATURE) | REL_OPPONENT | COUNT_YARD),
            scope: self_scope(),
        })
    );
}

#[test]
fn a_pump_per_artifact_or_enchantment_you_control_compiles() {
    // CR 205.2a: a counted object matches any of the type mask's bits.
    let set = battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::AnyOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Type(CardType::Enchantment),
        ]),
        Filter::Controller(Relation::You),
    ]));
    let row = part(IrScope::Attached, counted_pump(set)).expect("the counted pump compiles");
    assert_eq!(
        row.op,
        Op::ModPtCount(u64::from(ARTIFACT) | u64::from(ENCHANTMENT) | REL_YOU)
    );
    assert!(
        row.scope.attached,
        "CR 301.5f, 303.4m: the equipped creature"
    );
}

#[test]
fn a_size_of_battlefield_and_graveyard_zombies_is_a_plus_yard_count() {
    // CR 613.4a, 107.1a: "power and toughness are each equal to the number of
    // Zombies on the battlefield plus the number of Zombie cards in all
    // graveyards".
    let z = subtype("Stub");
    let field = battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Subtype("Stub".into()),
    ]));
    let yard = graveyards(Filter::AllOf(vec![
        Filter::Card,
        Filter::Subtype("Stub".into()),
    ]));
    let size = Value::Expr(Box::new(Expr::Add(
        Value::Count(Box::new(field)),
        Value::Count(Box::new(yard)),
    )));
    assert_eq!(
        part(IrScope::This, counted_size(size)),
        Ok(PartRow {
            op: Op::SetPtCount((u64::from(z) << 32) | COUNT_PLUS_YARD),
            scope: self_scope(),
        })
    );
}

#[test]
fn a_hand_count_still_packs_the_hand_bit() {
    let set = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    };
    assert_eq!(
        part(IrScope::This, counted_size(Value::Count(Box::new(set)))),
        Ok(PartRow {
            op: Op::SetPtCount(COUNT_HAND),
            scope: self_scope(),
        })
    );
}

#[test]
fn two_different_counts_refuse_as_an_amount() {
    // A static part adds one number to each side: two counts is not one.
    let one = Value::Count(Box::new(battlefield(Filter::Type(CardType::Creature))));
    let other = Value::Count(Box::new(graveyards(Filter::Card)));
    let c = Change::PumpExpr {
        power: one,
        toughness: other,
    };
    assert_eq!(
        part(IrScope::This, c),
        Err("engine:static amount".to_owned())
    );
}

#[test]
fn a_count_times_two_refuses_as_an_amount() {
    // CR 613.4c: the part carries no multiplier past the count itself.
    let set = Value::Count(Box::new(battlefield(Filter::Type(CardType::Creature))));
    let twice = Value::Expr(Box::new(Expr::Mul(Value::Fixed(2), set)));
    let c = Change::PumpExpr {
        power: twice.clone(),
        toughness: twice,
    };
    assert_eq!(
        part(IrScope::This, c),
        Err("engine:static amount".to_owned())
    );
}

#[test]
fn a_fixed_pump_is_still_a_fixed_part() {
    let c = Change::Pump {
        power: Amount::Fixed(2),
        toughness: Amount::Fixed(1),
    };
    assert_eq!(
        part(IrScope::This, c),
        Ok(PartRow {
            op: Op::ModPt { p: 2, t: 1 },
            scope: self_scope(),
        })
    );
}

#[test]
fn a_sum_whose_two_arms_differ_in_subtype_refuses() {
    // The walk reads one subtype for both zones, so the two arms must agree.
    let field = battlefield(Filter::Subtype("Stub".into()));
    let yard = graveyards(Filter::AllOf(vec![
        Filter::Card,
        Filter::Subtype("Other".into()),
    ]));
    let size = Value::Expr(Box::new(Expr::Add(
        Value::Count(Box::new(field)),
        Value::Count(Box::new(yard)),
    )));
    assert_eq!(
        part(IrScope::This, counted_size(size)),
        Err("engine:cda count".to_owned())
    );
}

#[test]
fn a_graveyard_count_alone_is_a_size() {
    // CR 604.3, 613.4a: "the number of creature cards in all graveyards"
    // sets the size, the cards of every graveyard counted; "in your
    // graveyard" counts its owner's.
    let creatures = Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]);
    let size = Value::Count(Box::new(graveyards(creatures.clone())));
    let p = part(IrScope::This, counted_size(size)).expect("the size compiles");
    assert_eq!(p.op, Op::SetPtCount(u64::from(CREATURE) | COUNT_YARD));
    let yours = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    }));
    let p = part(IrScope::This, counted_size(yours)).expect("the size compiles");
    assert_eq!(p.op, Op::SetPtCount(REL_YOU | COUNT_YARD));
}

#[test]
fn a_counted_pump_keeps_the_static_scope_it_was_made_with() {
    // CR 611.3a: the part reaches the objects the static named.
    let s = StaticAbility {
        scope: IrScope::Objects(ObjSet::One(gx_ir::filter::ObjRef::Source)),
        changes: vec![counted_pump(battlefield(Filter::Type(CardType::Creature)))],
        cond: None,
    };
    let row = row(&s, &Subtypes::default(), &mut Vec::new()).expect("the pump compiles");
    assert_eq!(row.parts[0].op, Op::ModPtCount(u64::from(CREATURE)));
    assert_eq!(row.parts[0].scope, self_scope());
}
