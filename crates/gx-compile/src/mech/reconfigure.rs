//! `gx-compile::mech::reconfigure`: reconfigure (CR 702.151) as two activated
//! abilities and a static row.
//!
//! "Reconfigure [cost]" is "[Cost]: Attach this permanent to another target
//! creature you control. Activate only as a sorcery" and "[Cost]: Unattach
//! this permanent. Activate only if this permanent is attached to a creature
//! and only as a sorcery" (CR 702.151a). The first row is equip's, with the
//! source barred from its own target; the second is `UNATTACH` on the source
//! behind a `SourceMatches(IsAttached)` leg. The static row is "this permanent
//! is not a creature while it is attached" (CR 702.151b): a layer 4 set of
//! its own non-creature types, gated on the source's attachment. The face
//! carries `CREATURE` in its `enchant` byte (unused by an Equipment) so that
//! attaching a creature Equipment is legal (CR 301.5c).
//!
//! Wrong compiles sit behind `toggle` for the scenario mutants.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md),
//! [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use super::{mark_equipment, subtype, types};
use crate::filter::{Refusal, Subtypes};
use crate::layout::{MAX_ABILITIES, Row, ability_row};
use gx_ir::ability::{ActCond, Limits};
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// Pushes the two abilities and the static row of reconfigure `m` onto `row`.
pub(super) fn keyword(m: &ManaCost, c: &Card, row: &mut Row, st: &Subtypes) -> Result<(), Refusal> {
    let refused = || "engine:reconfigure variant".to_owned();
    if !subtype(c, "Equipment") || !c.is(CardType::Creature) || m.x > 0 {
        return Err(refused());
    }
    if row.abilities.len() + 2 > MAX_ABILITIES {
        return Err("engine:ability count".into());
    }
    let cost = Cost {
        parts: vec![CostPart::Mana(*m)],
    };
    // CR 702.151a: another creature you control, at sorcery speed.
    let mut target = vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ];
    // Wrong (CR 702.151a): the Equipment may attach to itself.
    if !crate::toggle::on("reconfigure-attaches-itself") {
        target.push(Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))));
    }
    let sorcery = !crate::toggle::on("reconfigure-any-time");
    let attach = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::AllOf(target),
            players: Default::default(),
        }],
        effects: vec![Effect::Attach {
            what: ObjRef::Source,
            to: ObjRef::Target(0),
        }],
        ..Body::default()
    };
    let limits = Limits {
        sorcery,
        ..Limits::default()
    };
    row.abilities
        .push(ability_row(&cost, &limits, &attach, st, 0)?);
    // CR 702.151a: unattach, only if attached.
    let limits = Limits {
        sorcery,
        // Wrong (CR 702.151a): offered when it is not attached.
        cond: (!crate::toggle::on("reconfigure-unattach-always"))
            .then_some(ActCond::SourceMatches(Filter::IsAttached)),
        ..Limits::default()
    };
    let mut unattach = ability_row(&cost, &limits, &Body::default(), st, 0)?;
    unattach.ops = crate::routine::assemble_text("UNATTACH ctx.self\nRET")?;
    row.abilities.push(unattach);
    mark_equipment(row);
    row.mech.enchant = types::CREATURE;
    // CR 702.151b: not a creature while attached.
    if crate::toggle::on("reconfigure-keeps-creature") {
        return Ok(());
    }
    let kept: Vec<CardType> = c
        .types
        .iter()
        .copied()
        .filter(|t| *t != CardType::Creature)
        .collect();
    let lose = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Cda(Box::new(Cda {
            change: CdaChange::SetTypes(kept),
            cda: false,
        }))],
        cond: Some(StaticCond::SourceMatches(Box::new(Filter::IsAttached))),
    };
    if row.statics.len() == crate::statics::MAX_STATICS {
        return Err("engine:static count".into());
    }
    let r = crate::statics::row(&lose, st, &mut row.combat)?;
    row.ascend |= r.ascend;
    row.statics.push(r);
    Ok(())
}
