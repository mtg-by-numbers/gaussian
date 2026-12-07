//! `Cond::KickedWith(n)` (CR 702.33b, 702.33f) compiles to a read of the
//! source's `KICK_0` (n = 0) or `KICK_1` (n = 1) property then `NE ..., #0`;
//! as a trigger's intervening "if" (CR 603.4) it is a `cond::KICKED` row whose
//! value is the kicker's kick bit; an index above 1 refuses.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::spell::cond;

fn cost() -> Option<ManaCost> {
    Some(ManaCost {
        generic: 1,
        ..ManaCost::default()
    })
}

/// A sorcery: gain 1 life, then 2 more if `c`.
fn sorcery(c: Cond) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: cost(),
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![
                Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                Effect::If {
                    cond: c,
                    then: vec![Effect::GainLife(
                        PlayerSet::One(PlayerRef::You),
                        Value::Fixed(2),
                    )],
                    otherwise: Vec::new(),
                },
            ],
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// A creature with "when this enters, if `c`, you gain 2 life".
fn creature(c: Cond) -> Card {
    Card {
        types: vec![CardType::Creature],
        cost: cost(),
        pt: Some((2, 2)),
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(c),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 702.33f: the first kicker reads `KICK_0`, the second `KICK_1`.
#[test]
fn kicked_with_reads_its_kickers_property() {
    assert_eq!((prop::KICK_0, prop::KICK_1), (8, 9));
    for (n, p) in [(0, 8), (1, 9)] {
        let row = layout::compile(&sorcery(Cond::KickedWith(n)), &Subtypes::default())
            .expect("kicked-with compiles");
        let want = assemble_text(&format!(
            "GAIN_LIFE ctx.controller, #1\n\
             GET r0, ctx.self, #{p}\n\
             NE r0, r0, #0\n\
             JUMP_IF r0, #5\n\
             JUMP #6\n\
             GAIN_LIFE ctx.controller, #2\n\
             RET"
        ))
        .expect("expected ops");
        assert_eq!(format!("{:?}", row.ops), format!("{want:?}"), "n = {n}");
    }
}

/// There is no third kicker cost (CR 702.33b): an index above 1 refuses.
#[test]
fn kicked_with_a_third_kicker_refuses() {
    assert_eq!(
        layout::compile(&sorcery(Cond::KickedWith(2)), &Subtypes::default()).unwrap_err(),
        "compile:kicked with n"
    );
}

/// CR 603.4, 702.33f: an intervening "if it was kicked with its second
/// kicker" is the kicked row test masked to the second kick bit, and the
/// resolution re-check reads `KICK_1`.
#[test]
fn an_intervening_kicked_with_masks_the_trigger_test() {
    for (n, mask, p) in [(0u8, 1i16, 8), (1, 2, 9)] {
        let row = layout::compile(&creature(Cond::KickedWith(n)), &Subtypes::default())
            .expect("enters if kicked with compiles");
        let trig = &row.triggers[0];
        assert_eq!(trig.cond.kind, cond::KICKED);
        assert_eq!(trig.cond.value, mask);
        let want = assemble_text(&format!(
            "GET r0, ctx.self, #{p}\n\
             NE r0, r0, #0\n\
             JUMP_IF r0, #4\n\
             RET\n\
             GAIN_LIFE ctx.controller, #2\n\
             RET"
        ))
        .expect("expected ops");
        assert_eq!(format!("{:?}", trig.ops), format!("{want:?}"));
    }
    // CR 603.4: "if it wasn't kicked with its first kicker" negates the same masked test.
    let neg = creature(Cond::Not(Box::new(Cond::KickedWith(0))));
    let row = layout::compile(&neg, &Subtypes::default()).expect("the negation compiles");
    let trig = &row.triggers[0];
    assert_eq!(
        (trig.cond.kind, trig.cond.cmp, trig.cond.value),
        (cond::KICKED, 1, 1)
    );
}
