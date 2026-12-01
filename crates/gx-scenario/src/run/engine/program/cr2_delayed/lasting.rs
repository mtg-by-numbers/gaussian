//! `lasting` words compiled (CR 611.2b): the routine of an ability or spell
//! that makes one continuous effect on its first target (`ADD_EFFECT` with the
//! duration code), and the layer-7c part that effect holds. Mutations
//! (`mutant::cr2_delayed`) write the wrong duration code.

use super::super::ability::ABILITY_ROUTINES;
use super::super::{Ids, Row, ScenarioProgram, routine};

use crate::dsl::{Def, Owner, Until};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_delayed::M;
use gx_state::event::emit::dur;
use gx_view::ce::part::{Filter, Op, Part, Rel, layer};

fn code(until: Until, m: Mutation) -> u8 {
    match (until, m) {
        (_, Mutation::Cr2Delayed(M::DurationsNeverEnd)) => dur::INDEFINITE,
        (Until::NextTurn, _) => dur::UNTIL_YOUR_NEXT_TURN,
        (Until::WhileHere, _) => dur::WHILE_ON_BATTLEFIELD,
    }
}

/// The routines `d`'s `lasting` words make, written into `row`.
pub(super) fn row(d: &Def, mutation: Mutation, row: &mut Row) -> Result<(), String> {
    for l in &d.cr2_delayed.lasting {
        let read = if l.x { "GET r2, r1, #1; " } else { "" };
        let text = format!("{read}ADD_EFFECT #0, r0, #{}; RET", code(l.until, mutation));
        let ops = routine(Some(&text))?;
        match l.owner {
            Owner::Spell => row.ops = ops,
            Owner::Activated(i) => {
                row.abilities
                    .get_mut(i)
                    .ok_or("lasting follows an activated ability")?
                    .ops = ops;
            }
            Owner::Triggered(_) => return Err("lasting: spell or activated only".into()),
        }
    }
    Ok(())
}

/// The layer part of each effect, keyed by its routine and part 0.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        for l in &d.cr2_delayed.lasting {
            let routine = match l.owner {
                Owner::Spell => u16::try_from(i + 1).ok(),
                Owner::Activated(k) => u16::try_from(i * 8 + k)
                    .ok()
                    .and_then(|r| ABILITY_ROUTINES.checked_add(r)),
                Owner::Triggered(_) => None,
            }
            .ok_or((i, "lasting: no routine".to_string()))?;
            let part = Part {
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: if l.x { 2 } else { l.pump.0 },
                t: if l.x { 2 } else { l.pump.1 },
                // `pump x`: registers 2 and 2 hold the value fixed at resolution
                // (CR 611.2d); `XNotFixed` leaves them as the amounts.
                from_regs: l.x && mutation != Mutation::Cr2Delayed(M::XNotFixed),
                cda: false,
                filter: Filter {
                    self_only: false,
                    types_any: 0,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
            };
            p.effects.insert((routine, 0), part);
        }
    }
    Ok(())
}
