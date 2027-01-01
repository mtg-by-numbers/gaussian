//! `gx-compile::effects::live`: a rules-only effect over a live set
//! (`Recipient::Live`, CR 611.2c).
//!
//! "Creatures your opponents control attack this turn if able" changes no
//! characteristic, so its affected set is not locked as it resolves: it is
//! whatever matches when the rule is checked. Its record has no scope; each
//! part carries the five tests of the layer walk's filter ([`Scope`]), as a
//! static's does, read at every walk until the effect ends. A set that needs a
//! program filter beside them ("creatures without flying") carries it as a
//! static's scope does (`gx_view::ce::scope_filter`).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::EffectPart;
use crate::filter::{Refusal, Subtypes};
use crate::rule::{ATTACK_PLAYER, GOAD, GRANTED, LIVE_EXCLUDE, LIVE_SEAT};
use crate::statics::{Op, Rel, Scope};
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::Recipient;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// One object excluded from a live rules-only scope at resolution (CR 611.2c, 400.7, 608.2d).
#[derive(Clone, Copy)]
enum LiveExclude {
    Target(u8),
    Picked(u8),
}

/// The player a live set's controller test names: a target, the event's, the one a loop is at, or the controller of a target
/// (CR 109.4, 115.1, 611.2c).
fn seat_of(r: Relation) -> Option<PlayerRef> {
    match r {
        Relation::TargetPlayer(i) => Some(PlayerRef::Target(i)),
        Relation::EventSubject => Some(PlayerRef::EventSubject),
        // The player of this pass of a loop over players: the register has them as the effect is made.
        Relation::Bound(k) => Some(PlayerRef::Bound(k)),
        Relation::ControllerOf(o @ ObjRef::Target(_)) => Some(PlayerRef::ControllerOf(o)),
        _ => None,
    }
}

/// The player whose creatures the live set `on` is, when an effect names one (CR 109.4, 611.2c).
pub(super) fn player_of(on: &Recipient) -> Option<PlayerRef> {
    let Recipient::Live(set) = on else {
        return None;
    };
    match split_dynamic(set) {
        (_, seat, None) => seat,
        _ => None,
    }
}

/// Walks nested `AllOf` conjuncts of `f`, peeling off at most one [`seat_of`]
/// controller test and at most one object exclusion (`Target` or `Picked`).
fn peel_all_of(
    f: &Filter,
    seat: &mut Option<PlayerRef>,
    exclude: &mut Option<LiveExclude>,
    kept: &mut Vec<Filter>,
) {
    match f {
        Filter::AllOf(v) => {
            for p in v {
                peel_all_of(p, seat, exclude, kept);
            }
        }
        Filter::Controller(r) if seat.is_none() && seat_of(*r).is_some() => *seat = seat_of(*r),
        Filter::Not(b) if exclude.is_none() => match **b {
            Filter::SameObject(ObjRef::Target(i)) => *exclude = Some(LiveExclude::Target(i)),
            Filter::SameObject(ObjRef::Picked(k)) => *exclude = Some(LiveExclude::Picked(k)),
            _ => kept.push(f.clone()),
        },
        _ => kept.push(f.clone()),
    }
}

/// Strips at most one [`seat_of`] controller test (or
/// `players: One(Target)`) and at most one object exclusion
/// (`Not(SameObject(Target | Picked))`) from a live battlefield set's top-level
/// conjunction so the static scope compiles the rest.
fn split_dynamic(set: &ObjSet) -> (ObjSet, Option<PlayerRef>, Option<LiveExclude>) {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players,
        filter,
    } = set
    else {
        return (set.clone(), None, None);
    };
    let (rem_players, mut seat) = match players {
        Some(PlayerSet::One(p @ PlayerRef::Target(_))) => (None, Some(*p)),
        other => (*other, None),
    };
    let mut exclude = None;
    let mut kept = Vec::new();
    peel_all_of(filter, &mut seat, &mut exclude, &mut kept);
    let rest = match kept.len() {
        0 => Filter::Any,
        1 => kept.swap_remove(0),
        _ => Filter::AllOf(kept),
    };
    (
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: rem_players,
            filter: rest,
        },
        seat,
        exclude,
    )
}

/// `ADD_EFFECT` duration code for `d` (`ce::dur::*`, CR 611.2a, 611.2b).
///
/// "While it has a counter" also carries the counter's id in the high byte
/// (`ce::dur::WHILE_COUNTER`, CR 611.2b, 122.1).
pub(super) fn dur_code(d: gx_ir::continuous::Duration, st: &Subtypes) -> Result<u16, Refusal> {
    use gx_ir::continuous::Duration as D;
    Ok(match d {
        D::WhileAffectedHasCounter(k) => {
            super::WHILE_COUNTER | u16::from(crate::routine::counter::of(k, st)?) << 8
        }
        D::EndOfTurn => super::END_OF_TURN,
        D::Indefinite => super::INDEFINITE,
        D::UntilYourNextTurn => super::UNTIL_YOUR_NEXT_TURN,
        D::WhileSourceOnBattlefield => super::WHILE_ON_BATTLEFIELD,
        D::WhileYouControlSource => super::WHILE_CONTROLLED,
        D::WhileSourceTapped => super::WHILE_TAPPED,
        D::WhileSourcePhasedIn => super::WHILE_PHASED_IN,
        D::EndOfCombat => super::END_OF_COMBAT,
        D::UntilSourceCast => super::UNTIL_CAST,
        D::WhileSourceInExile => super::WHILE_IN_EXILE,
        D::EndOfYourNextTurn => super::END_OF_YOUR_NEXT_TURN,
        D::WhileYouControlTappedSource => super::WHILE_CONTROLLED_AND_TAPPED,
        D::UntilPaid(_) => super::UNTIL_PAID,
        D::EndOfItsNextCombat => super::END_OF_ITS_NEXT_COMBAT,
        D::DuringAddedCombat => super::DURING_ADDED_COMBAT,
        D::WhileAffectedTapped => super::WHILE_AFFECTED_TAPPED,
        D::DuringExtraTurn => super::DURING_EXTRA_TURN,
        D::UntilNextEndStep => super::UNTIL_STEP | super::END_STEP << 8,
        // Only [`duration`] has the player at hand.
        D::DuringNextTurnOf(_) => return Err("engine:next turn effect".to_owned()),
    })
}

/// The one object an effect is on.
pub(super) fn one_of(on: &Recipient) -> Option<ObjRef> {
    match on {
        Recipient::Target(i) => Some(ObjRef::Target(*i)),
        Recipient::Objects(ObjSet::One(o)) => Some(*o),
        _ => None,
    }
}

/// `x`, for a time that is of the controller of `o`, as an effect on that one object; `None` when it is one already.
/// The event's object is a group of one there, and the record names it alone.
pub(super) fn on_that(x: &Continuous, o: ObjRef) -> Option<Continuous> {
    let group = Recipient::Objects(ObjSet::EventGroup);
    (o == ObjRef::EventSubject && x.on == group).then(|| Continuous {
        on: Recipient::Objects(ObjSet::One(o)),
        ..x.clone()
    })
}

/// [`dur_code`] of any duration: one of a player's turn loads that player first, and names the register. The
/// controller of the effect's one object `on` is found as a turn begins, and of any other object refused.
pub(super) fn duration(
    d: gx_ir::continuous::Duration,
    on: Option<ObjRef>,
    c: &mut crate::routine::Compiled,
    t: &mut crate::routine::Text<'_>,
) -> Result<u16, Refusal> {
    let gx_ir::continuous::Duration::DuringNextTurnOf(p) = d else {
        return dur_code(d, t.st);
    };
    if let PlayerRef::ControllerOf(o) = p {
        return match on == Some(o) {
            true => Ok(super::DURING_NEXT_TURN_OF | super::OF_ITS_CONTROLLER << 8),
            false => Err("engine:next turn effect of another's controller".to_owned()),
        };
    }
    let of = crate::routine::player(&p, t)?;
    let r = t.reg()?;
    t.lines.push(format!("LOAD r{r}, {of}"));
    c.regs = c.regs.max(r + 1);
    Ok(super::DURING_NEXT_TURN_OF | u16::from(r) << 8)
}

/// `ADD_EFFECT` scoped to the members of set register `reg` (CR 611.2c).
pub(super) fn set_register(
    x: &Continuous,
    reg: u8,
    (part, dur): (usize, u16),
    c: &mut crate::routine::Compiled,
    t: &mut crate::routine::Text<'_>,
) -> Result<(), Refusal> {
    crate::layout::copy::line(x, c, t)?;
    super::emit_pump(x, c, t)?;
    let a = part as u16 | ((u16::from(reg) + 1) << 8);
    t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
    Ok(())
}

/// `ADD_EFFECT` of a live effect: no locked set, the part's own scope, and any
/// target player seat or excluded object register (CR 611.2c, 115.1, 400.7).
pub(super) fn line(
    x: &Continuous,
    set: &ObjSet,
    part: usize,
    dur: u16,
    c: &mut crate::routine::Compiled,
    t: &mut crate::routine::Text<'_>,
) -> Result<(), Refusal> {
    if super::block::needs_reg(x) {
        super::block::emit_reg(x, c, t)?;
        let a = part as u16 | super::LIVE_SCOPE;
        t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
        return Ok(());
    }
    let (_, seat, exclude) = split_dynamic(set);
    let seat_reg = match seat {
        None => None,
        Some(PlayerRef::Target(i)) => {
            c.targets = c.targets.max(i + 1);
            Some(t.copy(i))
        }
        Some(p) => {
            let r = crate::routine::player(&p, t)?;
            let n = match r.strip_prefix('r').and_then(|n| n.parse::<u8>().ok()) {
                Some(n) => n,
                None => {
                    let dst = t.reg()?;
                    // Wrong compile (scenario mutant `LiveSeatUsesSelf`, CR 611.2c): binds to controller.
                    let src = if crate::toggle::on("live-seat-uses-self") {
                        "ctx.controller"
                    } else {
                        &r
                    };
                    t.lines.push(format!("ADD r{dst}, {src}, #0"));
                    dst
                }
            };
            Some(n)
        }
    };
    let excl_op = match exclude {
        None => None,
        Some(LiveExclude::Target(i)) => {
            c.targets = c.targets.max(i + 1);
            Some(format!("r{}", t.copy(i)))
        }
        Some(LiveExclude::Picked(k)) => Some(t.picked_operand(k)?),
    };
    let (a, b) = match (seat_reg, excl_op) {
        (None, None) => (part as u16 | super::LIVE_SCOPE, "ctx.self".to_owned()),
        (Some(sr), None) => (part as u16 | super::LIVE_SCOPE, format!("r{sr}")),
        (None, Some(eo)) => (part as u16 | super::LIVE_SCOPE, eo),
        (Some(sr), Some(eo)) => (part as u16 | super::LIVE_SCOPE | (u16::from(sr) << 8), eo),
    };
    t.lines.push(format!("ADD_EFFECT #{a}, {b}, #{dur}"));
    Ok(())
}

/// `parts` of the effect `x`, each given its scope when `x` is live; a locked
/// effect's are returned as they are.
pub(super) fn scope(
    x: &Continuous,
    st: &Subtypes,
    mut parts: Vec<EffectPart>,
) -> Result<Vec<EffectPart>, Refusal> {
    let Recipient::Live(set) = &x.on else {
        return Ok(parts);
    };
    // CR 611.2c: only a change of the rules reads its objects live.
    // These kinds are served live via `effect_block` on `ce_scope::NONE`; the last two's
    // checks have a filter of their own for the attackers.
    use gx_prog::combat::Kind;
    let kinds = || {
        parts
            .iter()
            .filter_map(|p| p.block.as_deref())
            .map(|c| c.kind)
    };
    let bad_block = kinds().any(|k| {
        !matches!(
            k,
            Kind::BlockRequire
                | Kind::AssignAsUnblocked
                | Kind::CantBeBlockedBy
                | Kind::CantBeTargeted
                | Kind::CantAttackYou
                | Kind::AttackHostController
        )
    });
    let unfiltered = kinds().any(|k| {
        !matches!(
            k,
            Kind::CantBeBlockedBy | Kind::CantAttackYou | Kind::CantBeTargeted
        )
    });
    if !x.changes.iter().all(|c| matches!(c, Change::Rule(_))) || bad_block {
        return Err("engine:live effect changes".to_owned());
    }
    let (rest, seat, exclude) = split_dynamic(set);
    let sc = of(&rest, st)?;
    // A combat check's own scope has no program filter (`effect_block`).
    if (seat.is_some() && sc.ctl != Rel::Any) || (sc.prog.is_some() && unfiltered) {
        return Err("engine:live effect filter".to_owned());
    }
    let dyn_bits = if seat.is_some() { LIVE_SEAT } else { 0 }
        | if exclude.is_some() { LIVE_EXCLUDE } else { 0 };
    for p in &mut parts {
        // A check whose record holds the player in the register it reads takes no scope here.
        if dyn_bits != 0 && !bind(p, dyn_bits)? {
            continue;
        }
        p.live = Some(sc);
    }
    Ok(parts)
}

/// Has the rule of `p` read the player or the object that `bits` name: `false` for a ban on attacks or an order to attack, whose
/// check reads its own register.
fn bind(p: &mut EffectPart, bits: u16) -> Result<bool, Refusal> {
    let refused = || "engine:live effect changes".to_owned();
    if let Some(c) = p.block.as_deref() {
        use gx_prog::combat::Kind;
        let own = matches!(c.kind, Kind::CantAttackYou | Kind::AttackHostController) && p.from_regs;
        return own.then_some(false).ok_or_else(refused);
    }
    let Op::Rule(ref mut b) = p.op else {
        return Err(refused());
    };
    if p.from_regs || *b == ATTACK_PLAYER || *b & (LIVE_SEAT | LIVE_EXCLUDE | GRANTED | GOAD) != 0 {
        return Err(refused());
    }
    *b |= bits;
    Ok(true)
}

/// The scope of a live battlefield set, as a static's.
fn of(set: &ObjSet, st: &Subtypes) -> Result<Scope, Refusal> {
    let sc = crate::statics::scope(&gx_ir::statics::Scope::Objects(set.clone()), st, true)?;
    if sc.prog.is_some_and(|f| reads_the_source(&f)) || sc.self_only || sc.attached {
        return Err("engine:live effect filter".to_owned());
    }
    Ok(sc)
}

/// Whether `f` asks a thing of the effect's source, or of a zone, that the walk
/// reads off the source as it stands: the effect goes on once its source has left
/// or is asked again (CR 611.2a, 113.7a), so a choice made as it resolved ("the
/// creature type of your choice", CR 608.2d) or the source's own name is not there.
fn reads_the_source(f: &gx_prog::filter::Filter) -> bool {
    f.reads_zone()
        || f.reads_chosen()
        || f.reads_attached()
        || f.reads_protector()
        || f.reads_source_name()
        || f.reads_source_card()
        || f.reads_blocked_by()
}
