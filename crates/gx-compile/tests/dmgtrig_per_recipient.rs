//! Damage grouped by recipient (CR 603.2, 510.2) and "that much" (CR 120.3) as a
//! compiled trigger row: `Per::Recipient` sets `this::PER_RECIPIENT` on the row's
//! `this` byte beside the usual `seat` bits, and `Expr::EventAmount` reads
//! `ctx.event_n`.

gx_alloc::install!();

use gx_compile::dmgtrig::bits;
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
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

/// "Whenever this creature is dealt damage, you gain that much life."
fn dealt(per: Per) -> Card {
    card(
        DamageEvent {
            sources: Filter::Any,
            recipients: Recipients::Objects(Filter::SameObject(ObjRef::Source)),
            kind: gx_ir::dmgtrig::DamageKind::Any,
            subject: Subject::Recipient,
            per,
        },
        vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::EventAmount)),
        )],
    )
}

#[test]
fn per_recipient_sets_the_this_bit_and_that_much_reads_the_event_amount() {
    let row = layout::compile(&dealt(Per::Recipient), &Subtypes::default()).expect("compiles");
    let t = &row.triggers[0];
    assert_eq!(t.on, On::Damage);
    assert_eq!(t.seat, bits::OBJECT | bits::ON_RECIPIENT);
    assert_eq!(t.this, this::SOURCE | this::PER_RECIPIENT);
    let want = assemble_text("GAIN_LIFE ctx.controller, ctx.event_n\nRET").expect("assembles");
    assert_eq!(format!("{:?}", t.ops), format!("{want:?}"));
    let per_pair =
        layout::compile(&dealt(Per::SourceRecipient), &Subtypes::default()).expect("compiles");
    assert_eq!(
        per_pair.triggers[0].this,
        this::SOURCE,
        "no per-recipient bit"
    );
}

/// "Whenever one or more artifact creatures you control deal combat damage to a player."
#[test]
fn one_or_more_to_a_player_tests_the_sources() {
    let sources = Filter::AllOf(vec![
        Filter::Type(CardType::Artifact),
        Filter::Type(CardType::Creature),
    ]);
    let c = card(
        DamageEvent {
            sources,
            recipients: Recipients::Players(PlayerSet::All),
            kind: gx_ir::dmgtrig::DamageKind::Combat,
            subject: Subject::Source,
            per: Per::Recipient,
        },
        vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
    );
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    let t = &row.triggers[0];
    assert_eq!(t.seat, bits::PLAYER | bits::COMBAT);
    assert_eq!(t.this, this::PER_RECIPIENT);
    assert!(!t.filter.is_any(), "the filter tests the source");
}
