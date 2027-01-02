//! `gx-core::act::tally::attacked`: the opponents-attacked tally (CR 508.6,
//! 500.4; `OPPONENTS_ATTACKED`, id 20), written for a program that reads it.

use super::{ActError, Pre, edge};
use crate::replace::ReplError;
use gx_prog::spell::tally::attack_flag;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

/// CR 508.6, 508.1b: the declared attacker `obj` (the `ATTACKS_TURN` mark of
/// its declaration; one put onto the battlefield attacking never gets one, CR
/// 508.4) that was declared against a player sets the bit of that player in
/// its controller's mask, once: a bit the tally or the batch already holds
/// adds nothing (a second creature, a second combat). A creature declared
/// against a planeswalker or a battle attacked no player. `d` holds fresh
/// `chars`.
#[cold]
#[inline(never)]
pub(super) fn tally<G: EmitStore>(g: &mut G, d: &G::Derived, obj: u32, pre: &mut Pre<'_>)
where
    G::Derived: Buffer,
{
    let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(obj)) else {
        return;
    };
    let Some(e) = chars::get(&d.view(), usize::from(si)) else {
        return;
    };
    let by = usize::from(e.controller());
    let r = g.regions();
    let n = crate::control::combat::rows(r.combat).min(r.combatants.len());
    let Some(row) = r.combatants.get(..n).and_then(|cs| {
        cs.iter()
            .find(|c| c.obj == obj && c.flags & combat_role::MASK == combat_role::ATTACKER)
    }) else {
        return;
    };
    let target = row.declared_target;
    let seat = if target < crate::exec::SEAT_LIMIT {
        Some(target)
    } else if gx_state::mutant::on("opponents-attacked-counts-walkers") {
        // Engine point: a creature declared against a planeswalker or a
        // battle counts for the player that controls it (or protects it).
        let w = crate::control::combat::defended::defending_of_source(g, obj);
        (w != gx_prog::filter::NO_DEFENDING).then_some(u32::from(w))
    } else {
        None
    };
    let Some(s) = seat.filter(|&s| s < 8 && s as usize != by) else {
        return;
    };
    let bit = 1u16 << s;
    let stored = g
        .regions()
        .history
        .get(by)
        .and_then(|h| h.get(usize::from(gx_prog::spell::tally::OPPONENTS_ATTACKED)))
        .copied()
        .unwrap_or(0);
    // Engine point: once the seat has attacked a player, a later combat
    // tallies nothing (the first combat's opponents are all that count).
    if stored != 0 && gx_state::mutant::on("opponents-attacked-forgets-later-combat") {
        return;
    }
    // Engine point: every attacker adds its seat's bit, a bit already held
    // too (it carries into the next seat's), so the number is of creatures.
    let again = gx_state::mutant::on("opponents-attacked-counts-creatures")
        || gx_state::mutant::on("impulse-counts-attackers");
    if let Some(c) = pre.attacked.get_mut(by)
        && (again || (stored | *c) & bit == 0)
    {
        *c = c.saturating_add(bit);
        pre.any = true;
    }
}

/// #4402: the mark of a declared attacker (CR 508.1a) counts for the program's
/// attack watches; a creature put onto the battlefield attacking never gets
/// one (CR 508.4). `pulled` is whether `chars` is already fresh.
#[cold]
#[inline(never)]
pub(super) fn mark<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (i, ev): (usize, &Event),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let Some(now) = crate::marks::attacks::Attacks::written(ev) else {
        return Ok(());
    };
    let watched = !pcx.prog.history_watches().is_empty();
    let read = pcx.prog.tally_reads() & (1 << gx_prog::spell::tally::OPPONENTS_ATTACKED) != 0;
    if !watched && !read {
        return Ok(());
    }
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    if watched {
        let watches = pcx.prog.history_watches();
        if watches.iter().any(|w| w.edge == edge::ATTACK_POWER) {
            pre.read_after(i);
        }
        super::tally_watch_attack(g, d, pcx.prog, (ev.a, now.times > 1), pre);
        watch_defenders(g, d, pcx.prog, ev.a, pre);
    }
    if read {
        tally(g, d, ev.a, pre);
    }
    Ok(())
}

/// The total power of the creatures declared as attackers in this combat, now that they are tapped (CR 508.1,
/// 508.4), for the first of them: `None` if `obj` is another, so that a declaration counts once.
pub(super) fn total_power<G: EmitStore>(g: &mut G, d: &G::Derived, obj: u32) -> Option<i16>
where
    G::Derived: Buffer,
{
    let (r, v) = (g.regions(), d.view());
    let attacks = combat_role::MASK | combat_flag::ENTERED;
    let all = (r
        .combatants
        .iter()
        .take(crate::control::combat::rows(r.combat)))
    .filter(|c| c.flags & attacks == combat_role::ATTACKER);
    if all.clone().next()?.obj != obj {
        return None;
    }
    // Engine point (CR 508.1): wrong, the power of one attacker stands for all.
    let one = gx_state::mutant::on("attack-power-of-one-attacker");
    let sizes = all.take(if one { 1 } else { usize::MAX }).filter_map(|c| {
        let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(c.obj))?;
        chars::power(&v, usize::from(si))
    });
    Some(sizes.fold(0, i16::saturating_add))
}

/// Records `edge::ATTACKED_DEFENDERS` (a per-seat bitmask of defending seats whose player or
/// planeswalker `obj` was declared against; never a battle, CR 508.1, 508.4).
#[cold]
#[inline(never)]
fn watch_defenders<G: EmitStore>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    obj: u32,
    pre: &mut Pre<'_>,
) where
    G::Derived: Buffer,
{
    use gx_prog::spell::tally::{MAX_WATCHES, WATCH_FROM};
    let watches = prog.history_watches();
    if !watches
        .iter()
        .take(MAX_WATCHES)
        .any(|w| w.edge == edge::ATTACKED_DEFENDERS)
    {
        return;
    }
    let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(obj)) else {
        return;
    };
    let Some(e) = chars::get(&d.view(), usize::from(si)) else {
        return;
    };
    let by = e.controller();
    let r = g.regions();
    let n = crate::control::combat::rows(r.combat).min(r.combatants.len());
    let Some(target) = r
        .combatants
        .get(..n)
        .and_then(|cs| {
            cs.iter()
                .find(|c| c.obj == obj && c.flags & combat_role::MASK == combat_role::ATTACKER)
        })
        .map(|c| c.declared_target)
    else {
        return;
    };
    let def = if target < crate::exec::SEAT_LIMIT {
        Some(target as u8)
    } else if let Some(tsi) = gx_state::store::resolve(r.slots, ObjRef::from_u32(target))
        && let Some(te) = chars::get(&d.view(), usize::from(tsi))
    {
        let pw = chars::types(&te) & crate::control::combat::ty::PLANESWALKER != 0;
        pw.then_some(te.controller())
    } else {
        None
    };
    let Some(s) = def.filter(|&s| s < 8 && s != by) else {
        return;
    };
    let bit = 1u16 << s;
    for (k, w) in watches.iter().enumerate().take(MAX_WATCHES) {
        if w.edge == edge::ATTACKED_DEFENDERS {
            let stored = r
                .history
                .get(usize::from(by))
                .and_then(|h| h.get(usize::from(WATCH_FROM) + k))
                .copied()
                .unwrap_or(0);
            pre.watched_bit(by, k, stored, bit);
        }
    }
}

/// The flags (`gx_prog::spell::tally::attack_flag`) of the watches the attacker `obj` passes as
/// it is now (CR 508.1). `d` holds fresh `chars`.
#[cold]
#[inline(never)]
pub(crate) fn attack_flags<G: EmitStore>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn gx_view::derive::Program,
    obj: u32,
) -> u16
where
    G::Derived: Buffer,
{
    // Engine point: which watches have counted the creature is not kept.
    if gx_state::mutant::on("attack-watch-forgets-whom-it-counted") {
        return 0;
    }
    let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(obj)) else {
        return 0;
    };
    let Some(e) = chars::get(&d.view(), usize::from(si)) else {
        return 0;
    };
    let slot = g.regions().slots.get(usize::from(si));
    let watches = prog.history_watches();
    let mut flags = 0;
    let hit = |k| flags |= attack_flag(watches, k).unwrap_or(0);
    super::watch_hits(
        prog,
        watches,
        edge::ATTACKED,
        (&e, obj, slot),
        e.controller(),
        hit,
    );
    flags
}
