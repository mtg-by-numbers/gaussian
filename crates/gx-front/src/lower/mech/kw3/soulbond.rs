//! Soulbond (CR 702.95a): one printed ability is two enters triggers, each with
//! its intervening "if" (CR 603.4) and an optional pairing (CR 702.95b).
//!
//! - The permanent itself enters while its controller controls it, a creature
//!   that is not paired, and another such creature: that player may pick one of
//!   the others. The pick is one list from which nothing may be taken, so it is
//!   the "may" too (CR 608.2d).
//! - Another creature its controller controls enters while the permanent is an
//!   unpaired creature that player controls: it may be paired with that one.
//!
//! Both are asked again as the trigger resolves (CR 603.4), and the engine asks a
//! last time as it pairs the two (CR 702.95c). A creature that just entered is
//! never paired, so the second trigger tests only the permanent as it triggers.

use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The abilities a printed soulbond ability `a` lowers to, or `None` when `a`
/// is not one.
pub(super) fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Soulbond") {
        return None;
    }
    let plain = ["cost", "filter", "amount"].iter().all(|k| null(x.get(k)));
    Some(if plain {
        Ok(vec![itself(), another()])
    } else {
        Err("engine:mechanic Soulbond".to_owned())
    })
}

fn other() -> Filter {
    Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)))
}

/// An unpaired creature the ability's controller controls, `more` besides.
fn free(more: &[Filter]) -> Filter {
    let mut fs = vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ];
    // Test-only wrong lowering (CR 702.95d): a paired creature may be paired again.
    if !toggle::on("soulbond-takes-the-paired") {
        fs.push(Filter::Not(Box::new(Filter::Paired { with_source: false })));
    }
    fs.extend_from_slice(more);
    Filter::AllOf(fs)
}

/// [`free`], and still on the battlefield as the ability resolves (CR 603.4, 702.95c).
fn there() -> Filter {
    // Test-only wrong lowering (CR 603.4): one that is gone counts by what it was.
    if toggle::on("soulbond-asks-for-one-that-is-gone") {
        return free(&[]);
    }
    free(&[Filter::Zone(Zone::Battlefield)])
}

/// "When this creature enters": the pick among the others.
fn itself() -> Ability {
    let others = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: free(&[other()]),
    };
    let both = Cond::All(vec![
        Cond::Is(ObjRef::Source, there()),
        Cond::Compare(Num::Count(Box::new(others.clone())), Cmp::Ge, Num::Fixed(1)),
    ]);
    let pair = KeywordAct::Pair(others);
    trigger(
        Filter::SameObject(ObjRef::Source),
        vec![
            Effect::Intervening(both),
            Effect::KeywordAct(Box::new(pair)),
        ],
    )
}

/// "Whenever another creature you control enters": that one, or not.
fn another() -> Ability {
    let pair = Effect::KeywordAct(Box::new(KeywordAct::Pair(ObjSet::One(
        ObjRef::EventSubject,
    ))));
    // Test-only wrong lowering (CR 702.95a): the pairing is not optional.
    let act = if toggle::on("soulbond-not-optional") {
        pair
    } else {
        Effect::May(vec![pair])
    };
    // Test-only wrong lowering (CR 702.95a): only its own entering pairs it.
    let who = if toggle::on("soulbond-own-entry-only") {
        Filter::SameObject(ObjRef::Source)
    } else {
        other()
    };
    trigger(
        Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            who,
        ]),
        vec![
            Effect::Intervening(Cond::Is(ObjRef::Source, there())),
            Effect::If {
                cond: Cond::EventSubjectIs(there()),
                then: vec![act],
                otherwise: Vec::new(),
            },
        ],
    )
}

fn trigger(objects: Filter, effects: Vec<Effect>) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects,
        },
        body: Body {
            effects,
            ..Body::default()
        },
    }
}
