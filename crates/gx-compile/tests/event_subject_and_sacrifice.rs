//! Compilation tests for attached-host LKI sacrifice, live-or-LKI
//! event-subject controller, next-end-step delayed trigger, and self-leaves
//! `SourceBecame` with `AllOf` (CR 400.7, 603.7, 608.2h, 701.21a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, DelayedTrigger, Limits, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::delayed;
use gx_prog::op::Opcode;
use gx_prog::spell::this;

fn card_of(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities,
        ..Default::default()
    }
}

#[test]
fn sacrifice_attached_lki_event_subject_controller_and_next_end_delay() {
    let sac = Body {
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSourceLki)),
            set: ObjSet::One(ObjRef::AttachedToSourceLki),
            one: false,
        }],
        ..Default::default()
    };
    let c = compile(&sac, &Subtypes::default()).unwrap();
    assert!(c.ops.iter().any(|o| o.opcode == Opcode::Move as u8));

    let trig = Ability::Triggered {
        event: TriggerEvent::BecomesTapped(Filter::SameObject(ObjRef::AttachedToSource)),
        body: Body {
            effects: vec![Effect::LoseLife(
                PlayerSet::One(PlayerRef::ControllerOf(ObjRef::EventSubject)),
                Value::Fixed(2),
            )],
            ..Default::default()
        },
    };
    let row = layout::compile(&card_of(vec![trig]), &Subtypes::default()).unwrap();
    assert_ne!(row.triggers[0].this & this::GROUP, 0);

    let dt = Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: TriggerEvent::Step {
            step: Step::End,
            players: PlayerSet::All,
        },
        body: Body {
            effects: vec![Effect::Draw(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Default::default()
        },
        subject: None,
        once: true,
        next: true,
        hold: None,
        player: None,
        number: None,
        first: false,
        waits: None,
        combat: false,
    }));
    let act = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            effects: vec![dt],
            ..Default::default()
        },
    };
    let row = layout::compile(&card_of(vec![act]), &Subtypes::default()).unwrap();
    let delay = row.abilities[0]
        .ops
        .iter()
        .find(|o| o.opcode == Opcode::Delay as u8)
        .unwrap();
    assert_eq!(delay.c, delayed::ONCE);

    let zc = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Exile,
            objects: Filter::AllOf(vec![Filter::Any, Filter::SameObject(ObjRef::Source)]),
        },
        body: Body {
            effects: vec![Effect::Move(
                ObjSet::One(ObjRef::SourceBecame),
                Destination::Hand,
            )],
            ..Default::default()
        },
    };
    layout::compile(&card_of(vec![zc]), &Subtypes::default()).unwrap();
}
