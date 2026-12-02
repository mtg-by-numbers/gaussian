//! Target and cost-leg compilation helpers for [`super::compile`].

use gx_ir::cost::CostPart;
use gx_ir::effect::{Players, Target as IrTarget, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::spell;

use super::types;
use crate::filter::{self, Refusal, Site, Subtypes, zone_code};

pub(super) fn target(t: &IrTarget, site: Site, st: &Subtypes) -> Result<spell::Target, Refusal> {
    use types::{BATTLE, CREATURE, PLANESWALKER};
    let battlefield = 1u8 << zone_code(Zone::Battlefield);
    // "Target opponent" (CR 102.2, 115.1c): the flag bit in `types`.
    let opp = match t.players {
        Players::All => 0,
        Players::Opponents => spell::Target::OPPONENTS,
    };
    Ok(match t.kind {
        TargetKind::Player if t.filter == Filter::Any => spell::Target::plain(0, opp, true),
        TargetKind::Any if t.filter == Filter::Any => {
            spell::Target::plain(battlefield, CREATURE | PLANESWALKER | BATTLE | opp, true)
        }
        // "Target player or planeswalker" and the like: a player, or an
        // any-target object that also passes the filter (CR 115.4, 115.1).
        TargetKind::Any => spell::Target {
            filter: filter::compile(&t.filter, site, st)?,
            ..spell::Target::plain(battlefield, CREATURE | PLANESWALKER | BATTLE | opp, true)
        },
        TargetKind::Player => return Err("compile:player target filter".into()),
        TargetKind::Object(z) => {
            let (types, rem) = filter::peel_types(&t.filter);
            spell::Target {
                filter: filter::compile(&rem, site, st)?,
                ..spell::Target::plain(1 << zone_code(z), types, false)
            }
        }
    })
}

/// One cost part past mana and `{T}` as an engine leg (CR 118.3).
pub(super) fn leg(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    use spell::leg;
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    Ok(match part {
        CostPart::Sacrifice {
            set: ObjSet::One(ObjRef::Source),
            ..
        } => spell::Leg {
            kind: leg::SACRIFICE_SELF,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::Sacrifice {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None | Some(PlayerSet::One(PlayerRef::You)),
                    filter: f,
                },
            count,
        } => {
            // "Another": the source is not a candidate.
            let (kind, rest) = match f {
                x if *x == other => (leg::SACRIFICE_OTHER, Filter::Any),
                Filter::AllOf(v) if v.contains(&other) => (
                    leg::SACRIFICE_OTHER,
                    Filter::AllOf(v.iter().filter(|x| **x != other).cloned().collect()),
                ),
                x => (leg::SACRIFICE, x.clone()),
            };
            spell::Leg {
                kind,
                n: u16::from(*count),
                filter: filter::compile(&rest, Site::Other, st)?,
            }
        }
        CostPart::Sacrifice { .. } => return Err("engine:cost sacrifice".into()),
        CostPart::Discard {
            count,
            filter: f,
            random: false,
        } => spell::Leg {
            kind: leg::DISCARD,
            n: u16::from(*count),
            filter: filter::compile(f, Site::Other, st)?,
        },
        CostPart::Discard { .. } => return Err("engine:cost discard at random".into()),
        CostPart::PayLife(gx_ir::value::Value::Fixed(n)) => spell::Leg {
            kind: leg::LIFE,
            n: u16::try_from(*n).map_err(|_| "compile:life".to_owned())?,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::PayLife(_) => return Err("engine:cost life".into()),
        _ => return Err("engine:cost part".into()),
    })
}
