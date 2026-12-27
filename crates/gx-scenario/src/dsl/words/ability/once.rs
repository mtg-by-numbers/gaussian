//! `gx-scenario::dsl::words::ability::once`: the `once-each-turn` and `once-ever` (CR 602.5b),
//! `as-instant` (CR 602.5e) and `any-player` (CR 602.2) words after an
//! activated ability. A triggered ability's own `once-each-turn` (CR 603.2h) is a word of `triggered`.

use super::*;

/// `once-each-turn`: the last activated ability once per turn per permanent
/// (CR 602.5b).
pub(super) fn once_each_turn(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.costs.push(LegWord::OncePerTurn);
            }
            Ok(())
        }
        _ => err(c.line, "once-each-turn follows an activated ability"),
    }
}

/// `once-ever`: the last activated ability only once for the object's life
/// (CR 602.5b, 400.7).
pub(super) fn once_ever(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.costs.push(LegWord::OnceEver);
            }
            Ok(())
        }
        _ => err(c.line, "once-ever follows an activated ability"),
    }
}

/// `power-up`: the last activated ability is a power-up ability: only once, and less by its
/// source's own mana cost the turn that entered (CR 702.193a).
pub(super) fn power_up(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    once_ever(c, d)?;
    if let Some(a) = d.activated.last_mut() {
        a.costs
            .push(LegWord::ReduceIf(0, 0, FilterWords::default()));
    }
    Ok(())
}

/// `max-per-turn N`: the last activated ability no more than N times each turn
/// per permanent (CR 602.5b).
pub(super) fn max_per_turn(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = u16::try_from(c.uint("a count")?)
        .ok()
        .filter(|n| (1..=gx_prog::spell_legs::MAX_PER_TURN_N).contains(n))
        .ok_or_else(|| Problem {
            line,
            msg: "max-per-turn: a count of 1 to 8".into(),
        })?;
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.costs.push(LegWord::MaxPerTurn(n));
            }
            Ok(())
        }
        _ => err(line, "max-per-turn follows an activated ability"),
    }
}

/// `max-per-turn-count "FILTER"`: the last activated ability no more times
/// each turn per permanent than its activator controls permanents passing the
/// filter as it is begun (CR 602.5, 602.5b).
pub(super) fn max_per_turn_count(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let f = super::filter_words(line, &c.string("a filter")?)?;
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.costs.push(LegWord::MaxPerTurnCount(f));
            }
            Ok(())
        }
        _ => err(line, "max-per-turn-count follows an activated ability"),
    }
}

/// `any-player`: any player may activate the last activated ability (CR
/// 602.2); the activator pays its cost and controls it (CR 602.2a, 113.8).
pub(super) fn any_player(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.any_player = true;
            }
            Ok(())
        }
        _ => err(c.line, "any-player follows an activated ability"),
    }
}

/// `as-instant`: the last activated ability only as an instant (CR 602.5e).
pub(super) fn as_instant(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.last {
        Owner::Activated(i) => {
            if let Some(a) = d.activated.get_mut(i) {
                a.instant = true;
            }
            Ok(())
        }
        _ => err(c.line, "as-instant follows an activated ability"),
    }
}
