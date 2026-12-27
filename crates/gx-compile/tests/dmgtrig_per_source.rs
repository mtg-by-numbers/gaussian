//! Damage grouped by source (CR 603.2c, 510.2) and "that much" (CR 120.3) as a
//! compiled trigger row: `Per::Source` sets `this::PER_SOURCE` on the row's
//! `this` byte beside the usual `seat` bits, `Expr::EventAmount` reads
//! `ctx.event_n`, and `dmgtrig::groups` accepts source-side event-group reads
//! while refusing recipient-side ones.

gx_alloc::install!();

use gx_compile::dmgtrig::{bits, groups, this_bits};
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, this};

fn card(event: DamageEvent, effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Damage(Box::new(event)),
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// "Whenever this creature deals damage, you gain that much life."
fn deals(per: Per, kind: gx_ir::dmgtrig::DamageKind) -> DamageEvent {
    DamageEvent {
        sources: Filter::SameObject(ObjRef::Source),
        recipients: Recipients::Either,
        kind,
        subject: Subject::Source,
        per,
    }
}

#[test]
fn per_source_sets_the_this_bit_and_that_much_reads_the_event_amount() {
    let ev = deals(Per::Source, gx_ir::dmgtrig::DamageKind::Any);
    assert_eq!(this_bits(&ev), this::PER_SOURCE);
    let c = card(
        ev,
        vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::EventAmount)),
        )],
    );
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    let t = &row.triggers[0];
    assert_eq!(t.on, On::Damage);
    assert_eq!(t.seat, bits::EITHER);
    assert_eq!(t.this, this::SOURCE | this::PER_SOURCE);
    let want = assemble_text("GAIN_LIFE ctx.controller, ctx.event_n\nRET").expect("assembles");
    assert_eq!(format!("{:?}", t.ops), format!("{want:?}"));

    let combat = card(
        deals(Per::Source, gx_ir::dmgtrig::DamageKind::Combat),
        vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
    );
    let row_c = layout::compile(&combat, &Subtypes::default()).expect("combat compiles");
    assert_eq!(row_c.triggers[0].seat, bits::EITHER | bits::COMBAT);
    assert_eq!(row_c.triggers[0].this, this::SOURCE | this::PER_SOURCE);
}

/// "Whenever a creature deals damage, put a +1/+1 counter on that creature":
/// one trigger per source names one source object, so `EventGroup` compiles.
#[test]
fn per_source_on_source_side_allows_event_group_and_refuses_recipient_side() {
    let st = Subtypes::default();
    let put_counter = vec![Effect::AddCounters {
        on: ObjSet::EventGroup,
        counter: Counter::PlusOne,
        count: Value::Fixed(1),
    }];
    let on_source = DamageEvent {
        sources: Filter::Type(CardType::Creature),
        recipients: Recipients::Either,
        kind: gx_ir::dmgtrig::DamageKind::Any,
        subject: Subject::Source,
        per: Per::Source,
    };
    assert!(groups(&on_source));
    let row = layout::compile(&card(on_source, put_counter.clone()), &st)
        .expect("per-source reading its source compiles");
    let t = &row.triggers[0];
    assert_eq!(t.on, On::Damage);
    assert_eq!(t.seat, bits::EITHER);
    assert_eq!(t.this, this::PER_SOURCE | this::GROUP);

    let on_recipient = DamageEvent {
        sources: Filter::SameObject(ObjRef::Source),
        recipients: Recipients::Objects(Filter::Type(CardType::Creature)),
        kind: gx_ir::dmgtrig::DamageKind::Any,
        subject: Subject::Recipient,
        per: Per::Source,
    };
    assert!(!groups(&on_recipient));
    let err = layout::compile(&card(on_recipient, put_counter), &st).err();
    assert_eq!(
        err.as_deref(),
        Some("engine:event group without a batch of objects")
    );
}
