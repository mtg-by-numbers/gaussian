//! `gx-compile::routine::attackers`: how many of the attackers of a declaration attack, or
//! attacked, "you" (CR 508.6, 608.2h).
//!
//! "If two or more of those creatures are attacking you" in a trigger on a declaration of attackers
//! ([`follow::declared`]) is about the creatures of that declaration, the group of its event. The IR
//! says it as a count over the battlefield of the attacking creatures. As the attackers are declared
//! the two are the same, so the row's own test counts the battlefield; as the ability resolves one
//! of them may have left, and it still counts with what it was attacking. So the routine counts the
//! group: the engine tests a member that left by its last known information. A creature put onto the
//! battlefield attacking is no member (CR 508.4).
//!
//! "Attacked you" is the player it was declared against, whatever happened to it since.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_prog::filter::Filter as Packed;

use super::{Compiled, Text, follow, place_filter};
use crate::filter::{self, Refusal};

/// Whether `f` asks that a creature attacks "you", or attacked "you" this combat.
fn at_you(f: &Filter) -> bool {
    matches!(
        f,
        Filter::AttackingPlayer(Relation::You)
            | Filter::AttackingPlayerOrWalker(Relation::You)
            | Filter::AttackedControllerThisCombat
    )
}

/// What `s` asks of the attackers of the trigger's declaration, `None` for any other set.
fn asked(s: &ObjSet) -> Option<Vec<Filter>> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(v),
    } = s
    else {
        return None;
    };
    let those = follow::declared() && v.contains(&Filter::Attacking) && v.iter().any(at_you);
    // Being attacking, and on the battlefield, is part of what is asked of it, or is not asked.
    let rest = |f: &&Filter| !matches!(f, Filter::Attacking | Filter::Permanent);
    (those && !crate::toggle::on("attackers-of-you-counted-on-the-battlefield"))
        .then(|| v.iter().filter(rest).cloned().collect())
}

/// The filter over the event group for the count of `s`, `None` for a set that is not of the
/// attackers of the trigger's declaration.
pub(super) fn group(s: &ObjSet, c: &mut Compiled, t: &Text<'_>) -> Result<Option<String>, Refusal> {
    let Some(rest) = asked(s) else {
        return Ok(None);
    };
    let mut pf = filter::compile_regs(&Filter::AllOf(rest), t.st, &[], None)?;
    let of = Packed::EVENT_GROUP;
    let room = pf.atoms.get_mut(usize::from(pf.atoms_n));
    let (Some(to), [one, ..]) = (room, of.atoms) else {
        return Err("compile:filter atoms".into());
    };
    *to = one;
    pf.atoms_n += 1;
    pf.needs |= of.needs;
    c.reads_group = true;
    Ok(Some(place_filter(c, &pf)))
}
