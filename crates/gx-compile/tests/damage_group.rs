//! A damage trigger whose body reads "that creature" (CR 603.2, 120.3, 510.2):
//! one occurrence of damage names one object, the source or (for "is dealt
//! damage") the recipient, so the event group is that one member. The shapes
//! that group damage (a batch, or one trigger per recipient) stay refused
//! (`engine:event group without a batch of objects`).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::spell::{On, this};

/// "Put a +1/+1 counter on that creature."
fn counter_on_that() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::AddCounters {
            on: ObjSet::EventGroup,
            counter: Counter::PlusOne,
            count: Value::Fixed(1),
        }],
        ..Default::default()
    }
}

fn card(event: TriggerEvent) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event,
            body: counter_on_that(),
        }],
        ..Card::default()
    }
}

fn hits_a_player(per: Per) -> DamageEvent {
    DamageEvent {
        sources: Filter::Type(CardType::Creature),
        recipients: Recipients::Players(PlayerSet::Opponents(PlayerRef::You)),
        kind: gx_ir::dmgtrig::DamageKind::Combat,
        subject: Subject::Source,
        per,
    }
}

#[test]
fn a_creature_dealing_combat_damage_reads_that_creature() {
    let ev = TriggerEvent::Damage(Box::new(hits_a_player(Per::SourceRecipient)));
    let row = layout::compile(&card(ev), &Subtypes::default())
        .expect("a damage trigger reading its one-member group compiles");
    let tr = &row.triggers[0];
    assert_eq!(tr.on, On::Damage);
    assert!(!tr.batch);
    assert_ne!(tr.this & this::GROUP, 0, "the routine reads the group");
    assert_eq!(tr.this & this::BATCH, 0);
}

#[test]
fn a_creature_dealt_damage_reads_that_creature() {
    let ev = TriggerEvent::Damage(Box::new(DamageEvent {
        sources: Filter::Any,
        recipients: Recipients::Objects(Filter::Type(CardType::Creature)),
        kind: gx_ir::dmgtrig::DamageKind::Any,
        subject: Subject::Recipient,
        per: Per::SourceRecipient,
    }));
    let row = layout::compile(&card(ev), &Subtypes::default())
        .expect("a dealt-damage trigger reading its one-member group compiles");
    assert_ne!(row.triggers[0].this & this::GROUP, 0);
}

/// Limitation, not a rule: a batch of damage has no group of objects built, so it
/// stays refused; damage grouped by recipient names the sources that hit it
/// (CR 510.2, 603.2c, 608.2c) and compiles with the group read.
#[test]
fn damage_grouped_into_one_trigger_is_refused_only_as_a_batch() {
    let st = Subtypes::default();
    let batch = TriggerEvent::Batch(Box::new(TriggerEvent::Damage(Box::new(hits_a_player(
        Per::SourceRecipient,
    )))));
    let e = layout::compile(&card(batch), &st).err();
    assert_eq!(
        e.as_deref(),
        Some("engine:event group without a batch of objects")
    );
    let per_recipient = TriggerEvent::Damage(Box::new(hits_a_player(Per::Recipient)));
    let row = layout::compile(&card(per_recipient), &st).expect("the sources of a recipient");
    assert_ne!(row.triggers[0].this & this::GROUP, 0);
    assert_ne!(row.triggers[0].this & this::PER_RECIPIENT, 0);
}

/// CR 120.2: noncombat damage is one mark of the row, which leaves no room for a test of the
/// source beside a test of the recipient.
#[test]
fn noncombat_damage_is_a_mark_of_the_row() {
    use gx_compile::dmgtrig::{bits, row};
    let mut d = hits_a_player(Per::SourceRecipient);
    d.kind = gx_ir::dmgtrig::DamageKind::Noncombat;
    let (_, seat, _) = row(&d).expect("noncombat damage compiles");
    assert_eq!(seat & (bits::NONCOMBAT | bits::COMBAT), bits::NONCOMBAT);
    d.recipients = Recipients::Objects(Filter::Type(CardType::Creature));
    d.subject = Subject::Recipient;
    d.sources = Filter::SameObject(gx_ir::filter::ObjRef::Source);
    assert_eq!(
        row(&d).err(),
        Some("engine:noncombat damage of one source to a tested object".to_owned())
    );
}
