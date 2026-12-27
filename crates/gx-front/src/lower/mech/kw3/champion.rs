//! Champion (CR 702.72a): two linked triggered abilities (702.72b, 607.2k). As
//! it enters, its controller may exile another permanent they control of the
//! named kind, or it is sacrificed; as it leaves the battlefield, the exiled
//! card returns under its owner's control. A keyword with no kind, or with a
//! cost or number it does not print, refuses `engine:mechanic Champion`.

use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::pay::Pay;

/// The two abilities a printed champion ability `a` lowers to, or `None` when
/// `a` is not one.
pub(super) fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Champion") {
        return None;
    }
    let of = x.get("filter").filter(|f| !f.is_null());
    Some(match of {
        Some(f) if null(x.get("cost")) && null(x.get("amount")) => {
            crate::lower::filter::filter(f).map(champion)
        }
        _ => Err("engine:mechanic Champion".to_owned()),
    })
}

/// The enters and the leaves trigger of champion an object `of` passes.
fn champion(of: Filter) -> Vec<Ability> {
    let another = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            of,
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ]),
    };
    let exile = Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Move {
                set: another,
                count: 1,
                to: Destination::Exile,
            }],
        },
    }));
    let unless = Effect::If {
        cond: Cond::Not(Box::new(Cond::Paid(0))),
        then: vec![Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set: ObjSet::One(ObjRef::Source),
            one: false,
        }],
        otherwise: Vec::new(),
    };
    let back = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: Filter::ExiledWith { link: 0 },
        }),
        to: Dest::BattlefieldUnderOwner,
        tapped: false,
        controller: PlayerRef::You,
    }));
    let trigger = |event, effects| Ability::Triggered {
        event,
        body: Body {
            effects,
            ..Default::default()
        },
    };
    let leaves = TriggerEvent::Leaves(Filter::SameObject(ObjRef::Source));
    vec![
        trigger(super::enters(), vec![exile, unless]),
        trigger(leaves, vec![back]),
    ]
}
