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

/// Whether `effects` (or any nested effect) holds an [`gx_ir::effect::Effect::ModalPick`].
pub(super) fn has_modal_pick(effects: &[gx_ir::effect::Effect]) -> bool {
    crate::walk::all(effects)
        .iter()
        .any(|e| matches!(e, gx_ir::effect::Effect::ModalPick(_)))
}

/// Populates a spell row's `modes`, `mode_targets` and `mode_pick` from `b`,
/// refusing `ModalPick` outside a top-level spell effect (`engine:modes pick`)
/// or a surcharge with `{X}` or flex pips (`engine:modes surcharge`).
pub(super) fn spell_modes(row: &mut super::Row, b: &gx_ir::effect::Body) -> Result<(), Refusal> {
    use gx_ir::effect::Effect;
    match b.effects.as_slice() {
        [Effect::Modal(m)] => {
            if m.modes.iter().any(|(_, v)| has_modal_pick(v)) {
                return Err("engine:modes pick".into());
            }
            row.modes = u8::try_from(m.modes.len()).map_err(|_| "engine:modes")?;
            row.mode_targets = m.modes.iter().map(|(first, _)| *first).collect();
            row.mode_targets.push(row.targets.len() as u8);
        }
        [Effect::ModalPick(p)] => {
            if p.modal.modes.iter().any(|(_, v)| has_modal_pick(v)) {
                return Err("engine:modes pick".into());
            }
            if p.surcharge.x > 0 || !p.surcharge.flex.is_empty() {
                return Err("engine:modes surcharge".into());
            }
            let n = u8::try_from(p.modal.modes.len()).map_err(|_| "engine:modes")?;
            if p.min < 1 || p.min > p.max || p.max > n {
                return Err("engine:modes pick".into());
            }
            row.modes = n;
            row.mode_targets = p.modal.modes.iter().map(|(first, _)| *first).collect();
            row.mode_targets.push(row.targets.len() as u8);
            row.mode_pick = spell::ModePick {
                min: p.min,
                max: p.max,
                surcharge: super::pips(&p.surcharge),
            };
        }
        _ if has_modal_pick(&b.effects) => return Err("engine:modes pick".into()),
        _ => {}
    }
    Ok(())
}

/// Extracts `(modes, mode_targets)` for a triggered ability body (CR 603.3c),
/// refusing `ModalPick` outside a spell body (`engine:modes pick`).
pub(super) fn trigger_modes(
    body: &gx_ir::effect::Body,
    targets: usize,
) -> Result<(u8, Vec<u8>), Refusal> {
    use gx_ir::effect::Effect;
    if has_modal_pick(&body.effects) {
        return Err("engine:modes pick".into());
    }
    let modal = match body.effects.as_slice() {
        [Effect::Modal(m)] | [Effect::Intervening(_), Effect::Modal(m)] => Some(m),
        _ => None,
    };
    let Some(m) = modal else {
        return Ok((0, Vec::new()));
    };
    let n = u8::try_from(m.modes.len()).map_err(|_| "engine:modes")?;
    let mut mt: Vec<u8> = m.modes.iter().map(|(first, _)| *first).collect();
    mt.push(targets as u8);
    Ok((n, mt))
}
