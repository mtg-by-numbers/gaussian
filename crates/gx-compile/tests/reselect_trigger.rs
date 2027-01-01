//! The declare attackers window as a trigger row's condition (CR 603.4,
//! 500.1): a leading `Intervening(OnEvent(DuringStep(DeclareAttackers)))`
//! folds into `cond::STEP` with the step's id, tested when the event occurs.
//! The routine keeps nothing of it (no resolution test); a `DuringStep` in a
//! routine `If` stays refused (`ir_seam_m1combat.rs`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::spell::cond;

fn card(lead: Effect) -> Card {
    Card {
        types: vec![CardType::Artifact],
        cost: Some(ManaCost {
            generic: 0,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    lead,
                    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 603.4: the window is the row's test, with the declare attackers step's
/// id (5), and the routine is the body alone.
#[test]
fn the_window_folds_into_the_rows_step_condition() {
    let lead = Effect::Intervening(Cond::OnEvent(Box::new(Cond::DuringStep(
        Step::DeclareAttackers,
    ))));
    let row = layout::compile(&card(lead), &Subtypes::default()).expect("compiles");
    assert_eq!(row.triggers.len(), 1, "{:?}", row.triggers);
    let t = &row.triggers[0];
    assert_eq!((t.cond.kind, t.cond.value), (cond::STEP, 5), "{:?}", t.cond);
    let want = assemble_text("DRAW ctx.controller, #1\nRET").expect("expected ops");
    assert_eq!(format!("{:?}", t.ops), format!("{want:?}"));
}

/// Without the `OnEvent` wrapper the window is an intervening "if": the row runs the routine's own
/// test, which the ability makes again as it resolves (CR 603.4). It is not this ability's shape.
#[test]
fn a_bare_step_test_is_asked_twice() {
    let lead = Effect::Intervening(Cond::DuringStep(Step::DeclareAttackers));
    let row = layout::compile(&card(lead), &Subtypes::default()).unwrap();
    let t = &row.triggers[0];
    assert_eq!(t.cond.kind, gx_prog::spell::cond::TESTED);
    // The test is the first thing its routine does.
    let (start, end) = gx_prog::spell::tested::ops_of(t.cond.value);
    assert_eq!((start, usize::from(end) < t.ops.len()), (0, true));
}
