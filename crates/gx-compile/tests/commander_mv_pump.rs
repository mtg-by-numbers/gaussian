//! A static pump of the greatest mana value among the controller's commanders
//! (the release's command-zone and battlefield union) compiles to the layer-7c counted
//! part with [`COUNT_CMDR_MV`] (CR 202.3, 613.4c, 903.3); any other maximum
//! keeps `engine:static amount`. Hand-built IR.

gx_alloc::install!();

use gx_compile::count::COUNT_CMDR_MV;
use gx_compile::filter::Subtypes;
use gx_compile::statics::{Op, PartRow, Scope, row};
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value;

/// The release's two-arm union: command-zone commander cards and battlefield
/// commander permanents, each owned by the ability's controller.
fn commander_sets() -> ObjSet {
    let filter = || Filter::AllOf(vec![Filter::Commander, Filter::Owner(Relation::You)]);
    ObjSet::Union(vec![
        ObjSet::Zone {
            zone: Zone::Command,
            players: None,
            filter: filter(),
        },
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: filter(),
        },
    ])
}

/// The greatest mana value over `set` (CR 202.3).
fn most(set: ObjSet) -> Value {
    Value::Expr(Box::new(Expr::Most(Prop::ManaValue, set)))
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

#[test]
fn a_pump_of_the_greatest_commander_mana_value_compiles() {
    let amount = most(commander_sets());
    let sc = Scope {
        attached: true,
        ..Scope::default()
    };
    assert_eq!(
        part(
            IrScope::Attached,
            Change::PumpExpr {
                power: amount.clone(),
                toughness: amount,
            }
        ),
        Ok(PartRow {
            ext: 0,
            op: Op::ModPtCount(COUNT_CMDR_MV),
            scope: sc,
        })
    );
}

#[test]
fn a_maximum_over_other_sets_keeps_its_refusal() {
    // The same shape over creatures is not the commanders' amount: the static
    // path keeps `engine:static amount`.
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    };
    let amount = most(set);
    let e = part(
        IrScope::This,
        Change::PumpExpr {
            power: amount.clone(),
            toughness: amount,
        },
    )
    .expect_err("not a counted pump");
    assert_eq!(e, "engine:static amount");
}
