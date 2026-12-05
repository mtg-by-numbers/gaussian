//! Target and cost-leg compilation helpers for [`super::compile`].

use gx_ir::ability::{ActCond, Step};
use gx_ir::cost::CostPart;
use gx_ir::effect::{Body, Destination, Players, Target as IrTarget, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::spell::{self, On, seat, this};

use super::{MAX_TARGETS, Row, types};
use crate::filter::{self, Refusal, Site, Subtypes, zone_code};
use crate::routine;

pub(super) fn target(t: &IrTarget, site: Site, st: &Subtypes) -> Result<spell::Target, Refusal> {
    use types::{BATTLE, CREATURE, PLANESWALKER};
    let battlefield = 1u8 << zone_code(Zone::Battlefield);
    // "Target opponent" (CR 102.2, 115.1c): the flag bit in `types`.
    let opp = match t.players {
        Players::All => 0,
        Players::Opponents => spell::Target::OPPONENTS,
    };
    // CR 702.174m: a promised-only target is its plain base, marked.
    let (kind, gift_only) = match t.kind {
        TargetKind::GiftOnly(b) => (base(b), true),
        k => (k, false),
    };
    let mut out = match kind {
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
        // SEAM-LOW-1 (seam 12-04): built by the kicked-target lane.
        TargetKind::KickedOnly(_) => return Err("engine:kicked target".into()),
        TargetKind::Object(z) => {
            let (types, rem) = filter::peel_types(&t.filter);
            spell::Target {
                filter: filter::compile(&rem, site, st)?,
                ..spell::Target::plain(1 << zone_code(z), types, false)
            }
        }
        TargetKind::GiftOnly(_) => unreachable!("unwrapped above"),
    };
    out.gift_only = gift_only;
    Ok(out)
}

/// The plain kind of a conditional target (CR 115.1).
fn base(b: TargetBase) -> TargetKind {
    match b {
        TargetBase::Player => TargetKind::Player,
        TargetBase::Object(z) => TargetKind::Object(z),
        TargetBase::Any => TargetKind::Any,
    }
}

/// Compiles a target list, refusing a gift-only target before a plain one
/// (CR 702.174m, 601.2c).
pub(super) fn targets(
    ts: &[IrTarget],
    site: Site,
    st: &Subtypes,
) -> Result<Vec<spell::Target>, Refusal> {
    let mut out = Vec::with_capacity(ts.len());
    let mut gift = false;
    for t in ts {
        let x = target(t, site, st)?;
        if x.gift_only {
            gift = true;
        } else if gift {
            return Err("compile:gift target order".into());
        }
        out.push(x);
    }
    Ok(out)
}

/// Drops the "not the source" atom at any depth of a conjunction,
/// collapsing what is left. A `leg::TAP_POWER` leg never takes
/// the source as a candidate (CR 702.122a), so the atom carries nothing for
/// it; a `leg::TAP_UNTAPPED` leg lets the source pay when it passes the
/// filter, so there it stays (CR 109.2, 602.2b).
fn without_other(f: &Filter) -> Filter {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    if *f == other {
        return Filter::Any;
    }
    let Filter::AllOf(v) = f else {
        return f.clone();
    };
    let mut rest: Vec<Filter> = v
        .iter()
        .map(without_other)
        .filter(|x| *x != Filter::Any)
        .collect();
    match rest.len() {
        0 => Filter::Any,
        1 => rest.pop().unwrap_or(Filter::Any),
        _ => Filter::AllOf(rest),
    }
}

/// Whether `f` names the source anywhere ("another", CR 109.2): a chosen
/// move leg keeps no such atom.
fn mentions_source(f: &Filter) -> bool {
    match f {
        Filter::SameObject(ObjRef::Source) => true,
        Filter::Not(x) => mentions_source(x),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(mentions_source),
        _ => false,
    }
}

/// A move cost leg (CR 118.3, 602.2b): a permanent the activator controls
/// returns to its owner's hand (CR 400.3) or is exiled (CR 406.2), the
/// activator choosing; or the ability's own source does, one object and no
/// choice (`spell_legs::MOVE_SELF`, `::MOVE_SELF_EXILE`, CR 602.2b, 608.2h).
/// "Another", moving more than the source itself, other zones and other
/// destinations stay refused.
fn move_leg(
    set: &ObjSet,
    count: u8,
    to: Destination,
    st: &Subtypes,
) -> Result<spell::Leg, Refusal> {
    // CR 602.2b: "exile this" / "return this to its owner's hand" moves the
    // source, which the activator chose nothing for; the ability's effect
    // then reads its last-known information (CR 608.2h).
    if let (ObjSet::One(ObjRef::Source), Destination::Hand | Destination::Exile) = (set, to) {
        if count != 1 {
            return Err("engine:cost move".into());
        }
        return Ok(spell::Leg {
            kind: if to == Destination::Hand {
                gx_prog::spell_legs::MOVE_SELF
            } else {
                gx_prog::spell_legs::MOVE_SELF_EXILE
            },
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    let (
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None | Some(PlayerSet::One(PlayerRef::You)),
            filter: f,
        },
        Destination::Hand | Destination::Exile,
    ) = (set, to)
    else {
        return Err("engine:cost move".into());
    };
    if count == 0 || mentions_source(f) {
        return Err("engine:cost move".into());
    }
    Ok(spell::Leg {
        kind: if to == Destination::Hand {
            spell::leg::MOVE
        } else {
            spell::leg::MOVE_EXILE
        },
        n: u16::from(count),
        filter: filter::compile(f, Site::Other, st)?,
    })
}

/// The filter of a tap cost (CR 602.2b, 702.122a): a shared battlefield set
/// the activator controls, as the sacrifice arm reads its set.
fn tap_set(set: &ObjSet, another: bool, st: &Subtypes) -> Result<gx_prog::filter::Filter, Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players,
        filter: f,
    } = set
    else {
        return Err("engine:cost tap".into());
    };
    if !(players.is_none() || *players == Some(PlayerSet::One(PlayerRef::You))) {
        return Err("engine:cost tap".into());
    }
    let f = if another { without_other(f) } else { f.clone() };
    filter::compile(&f, Site::Other, st)
}

/// A sacrifice cost's set as a leg (CR 602.2b, 701.5a): "another" drops the
/// source as a candidate, and a set that is anything but the activator's own
/// battlefield permanents is not compiled.
fn sacrifice_leg(set: &ObjSet, count: u16, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    use spell::leg;
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None | Some(PlayerSet::One(PlayerRef::You)),
        filter: f,
    } = set
    else {
        return Err("engine:cost sacrifice".into());
    };
    // "Another": the source is not a candidate.
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let (kind, rest) = match f {
        x if *x == other => (leg::SACRIFICE_OTHER, Filter::Any),
        Filter::AllOf(v) if v.contains(&other) => (
            leg::SACRIFICE_OTHER,
            Filter::AllOf(v.iter().filter(|x| **x != other).cloned().collect()),
        ),
        x => (leg::SACRIFICE, x.clone()),
    };
    Ok(spell::Leg {
        kind,
        n: count,
        filter: filter::compile(&rest, Site::Other, st)?,
    })
}

/// One cost part past mana and `{T}` as an engine leg (CR 118.3).
pub(crate) fn leg(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    use spell::leg;
    Ok(match part {
        CostPart::Sacrifice {
            set: ObjSet::One(ObjRef::Source),
            ..
        } => spell::Leg {
            kind: leg::SACRIFICE_SELF,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::Sacrifice { set, count } => sacrifice_leg(set, u16::from(*count), st)?,
        CostPart::Discard {
            count,
            filter: f,
            random: false,
        } => spell::Leg {
            kind: leg::DISCARD,
            n: u16::from(*count),
            filter: filter::compile(f, Site::Other, st)?,
        },
        CostPart::Discard {
            count, filter: f, ..
        } => random_discard(*count, f)?,
        CostPart::PayLife(gx_ir::value::Value::Fixed(n)) => spell::Leg {
            kind: leg::LIFE,
            n: u16::try_from(*n).map_err(|_| "compile:life".to_owned())?,
            filter: gx_prog::filter::Filter::ANY,
        },
        // CR 903.4, 903.4f: life equal to the colours in the activator's
        // commanders' colour identity is one leg the engine pays from the
        // seat's identity, none of the leg's own number
        // (`gx-core::control::activate::costs::identity_life`).
        CostPart::PayLife(gx_ir::value::Value::Expr(e))
            if **e == gx_ir::arith::Expr::IdentityColours(PlayerRef::You) =>
        {
            spell::Leg {
                kind: leg::LIFE_IDENTITY,
                n: 0,
                filter: gx_prog::filter::Filter::ANY,
            }
        }
        CostPart::PayLife(_) => return Err("engine:cost life".into()),
        // CR 602.2b: a tap of other permanents the activator controls, and
        // CR 702.122a: crew's any-number tap whose power sums to `n`.
        CostPart::TapUntapped { count, set } => spell::Leg {
            kind: leg::TAP_UNTAPPED,
            n: u16::from(*count),
            filter: tap_set(set, false, st)?,
        },
        CostPart::TapPower { power, set } => spell::Leg {
            kind: leg::TAP_POWER,
            n: u16::from(*power),
            filter: tap_set(set, true, st)?,
        },
        // CR 601.2f, 118.7: not paid, but lowers the mana cost's generic part
        // by `per` for each counted permanent (`gx-core::control::activate::
        // costs::reduce`).
        CostPart::ReduceGenericEach { per, filter: f } => spell::Leg {
            kind: leg::REDUCE_EACH,
            n: u16::from(*per),
            filter: filter::compile(f, Site::Other, st)?,
        },
        // Seam M1-IR2 (M1S-1, M1T-3): built by those lanes.
        // CR 118.3, 602.2b, 400.3, 406.2: return a permanent the activator
        // controls to its owner's hand, or exile it, the activator choosing
        // which. "Another" and a move of the source itself stay refused.
        CostPart::Move { set, count, to } => move_leg(set, *count, *to, st)?,
        CostPart::ReduceGenericIf { .. } => return Err("engine:cost reduce if not built".into()),
        // CR 118.3, 602.2b, 122.6: counters put on or removed from the source
        // as a cost. The legs carry the count in bits 0 to 7 and the kind in
        // bits 8 to 15.
        CostPart::PutCountersOnSource { kind, count } => spell::Leg {
            kind: leg::ADD_COUNTERS_SELF,
            n: u16::from(*count) | u16::from(counter_id(*kind)) << 8,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::RemoveCounters {
            from: ObjRef::Source,
            counter: Some(kind),
            count: gx_ir::value::Value::Fixed(n),
        } => {
            let count = u8::try_from(*n)
                .ok()
                .filter(|&n| n >= 1)
                .ok_or_else(|| "compile:counter count".to_owned())?;
            spell::Leg {
                kind: leg::REMOVE_COUNTERS_SELF,
                n: u16::from(count) | u16::from(counter_id(*kind)) << 8,
                filter: gx_prog::filter::Filter::ANY,
            }
        }
        CostPart::RemoveCounters { .. } => return Err("engine:cost remove counters".into()),
        _ => return Err("engine:cost part".into()),
    })
}

/// The activation leg of condition `cond` (CR 602.5b): never paid, tested when
/// the ability is begun. Seam M1-IR2: each lane (M1T-2, M1R-7, M1L-17)
/// replaces its own arm.
pub(super) fn act_cond(cond: &ActCond, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    match cond {
        // CR 602.5b: the engine counts the activator's phased-in permanents
        // that pass `filter` (the source counts when it passes) when the
        // ability is offered; the cost stage passes the leg by.
        ActCond::Controls { n, filter: f } => Ok(spell::Leg {
            kind: spell::leg::REQUIRES_CONTROL,
            n: u16::from(*n),
            filter: filter::compile(f, Site::Other, st)?,
        }),
        ActCond::SharedName { .. } => Err("engine:activation shared name not built".into()),
        ActCond::LifeAtLeastAboveStart(_) => {
            Err("engine:activation life above start not built".into())
        }
    }
}

/// The counter id a [`gx_ir::effect::Counter`] names (CR 122.1), as an
/// activation cost's counter word reads it.
fn counter_id(c: gx_ir::effect::Counter) -> u8 {
    use gx_ir::effect::Counter;
    match c {
        Counter::PlusOne => routine::counter::PLUS_ONE,
        Counter::MinusOne => routine::counter::MINUS_ONE,
        Counter::Stun => routine::counter::STUN,
        Counter::Page => routine::counter::PAGE,
        Counter::Lore => routine::counter::LORE,
        Counter::Level => routine::counter::LEVEL,
        Counter::Charge => routine::counter::CHARGE,
    }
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
            if n < 2 {
                return Err("engine:modes".into());
            }
            if p.min < 1 || p.min > p.max || p.max > n {
                return Err("engine:modes pick".into());
            }
            let surcharge = super::pips(&p.surcharge);
            if (p.min != 1 || p.max == 1) && surcharge != [0; 8] {
                return Err("engine:modes surcharge".into());
            }
            row.modes = n;
            row.mode_targets = p.modal.modes.iter().map(|(first, _)| *first).collect();
            row.mode_targets.push(row.targets.len() as u8);
            row.mode_pick = spell::ModePick {
                min: p.min,
                max: p.max,
                surcharge,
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

/// The step id of a step (16's `STEP` words; `gx-core::control::step::id`).
pub(super) const fn step_id(s: Step) -> u8 {
    match s {
        Step::Upkeep => 1,
        Step::Draw => 2,
        Step::PrecombatMain => 3,
        Step::BeginCombat => 4,
        Step::PostcombatMain => 9,
        Step::End => 10,
    }
}

/// A trigger's player relation ("you", "an opponent", "a player").
pub(super) fn seat_of(p: &PlayerSet) -> Result<u8, Refusal> {
    Ok(match p {
        PlayerSet::One(PlayerRef::You) => seat::YOU,
        PlayerSet::All => seat::ANY,
        PlayerSet::Opponents(PlayerRef::You) => seat::OPPONENT,
        _ => return Err("engine:trigger player".into()),
    })
}

/// A step trigger's player relation: [`seat_of`]'s, or "the controller of
/// the object this is attached to" (CR 303.4, 603.2), which only a step row
/// reads (`gx-core::trigger::program`).
pub(super) fn step_seat_of(p: &PlayerSet) -> Result<u8, Refusal> {
    match p {
        PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource)) => {
            Ok(seat::HOST_CONTROLLER)
        }
        _ => seat_of(p),
    }
}

/// Splits "this" (`SameObject(Source)`) or "another" (its negation) off
/// the top of a trigger's object filter (CR 109.2, 603.6a): the relation
/// and the rest.
pub(super) fn this_of(f: &Filter) -> (u8, Filter) {
    let me = |x: &Filter| *x == Filter::SameObject(ObjRef::Source);
    let not_me = |x: &Filter| matches!(x, Filter::Not(b) if me(b));
    match f {
        x if me(x) => (this::SOURCE, Filter::Any),
        x if not_me(x) => (this::OTHER, Filter::Any),
        Filter::AllOf(v) => {
            let rel = if v.iter().any(me) {
                this::SOURCE
            } else if v.iter().any(not_me) {
                this::OTHER
            } else {
                this::ANY
            };
            let mut rest: Vec<Filter> =
                v.iter().filter(|x| !me(x) && !not_me(x)).cloned().collect();
            let rest = match rest.len() {
                0 => Filter::Any,
                1 => rest.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(rest),
            };
            (rel, rest)
        }
        x => (this::ANY, x.clone()),
    }
}

/// The event of a zone change (from, to), if the engine buckets it (03
/// "Bucket keys").
pub(super) fn zone_change(from: Option<Zone>, to: Zone) -> Result<On, Refusal> {
    use Zone::{Battlefield, Exile, Graveyard, Hand};
    Ok(match (from, to) {
        (None, Battlefield) => On::Enter,
        (Some(Battlefield), Graveyard) => On::Die,
        (Some(Battlefield), Exile) => On::LeaveToExile,
        (Some(Battlefield), Hand) => On::LeaveToHand,
        (None, Graveyard) => On::ToGraveyard,
        _ => return Err("engine:zone change trigger".into()),
    })
}

/// Whether condition `c` tests whether the spell was kicked (CR 702.33d, 702.33f).
fn cond_mentions_kick(c: &gx_ir::flow::Cond) -> bool {
    use gx_ir::flow::Cond;
    match c {
        Cond::Kicked | Cond::KickedWith(_) => true,
        Cond::Not(x) | Cond::OnEvent(x) => cond_mentions_kick(x),
        Cond::All(v) | Cond::Any(v) => v.iter().any(cond_mentions_kick),
        Cond::Compare(_, _, _) | Cond::Is(_, _) | Cond::Paid(_) | Cond::GiftPromised => false,
        // Seam M1-IR2 (M1L-17, M1L-22): none reads a kick.
        Cond::OpponentHasMore(_)
        | Cond::Monarch(_)
        | Cond::HighestAmong(..)
        | Cond::SubjectHadCounters
        | Cond::EventSubjectIs(_) => false,
    }
}

/// Walks `list` collecting target-index bitmasks `kicked` (used inside a
/// kick-gated branch) and `uncond` (used unconditionally outside every
/// kick-gated branch, or in both branches of a kick-gated `If`).
fn walk_kicked_targets(
    list: &[gx_ir::effect::Effect],
    in_kicked: bool,
    kicked: &mut u8,
    uncond: &mut u8,
) {
    use gx_ir::effect::Effect;
    for e in list {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                let cm = routine::targets::cond_mask(cond);
                if in_kicked || cond_mentions_kick(cond) {
                    *kicked |= cm;
                } else {
                    *uncond |= cm;
                }
                if in_kicked {
                    walk_kicked_targets(then, true, kicked, uncond);
                    walk_kicked_targets(otherwise, true, kicked, uncond);
                } else if cond_mentions_kick(cond) {
                    let (mut tk, mut tu) = (0u8, 0u8);
                    let (mut ek, mut eu) = (0u8, 0u8);
                    walk_kicked_targets(then, false, &mut tk, &mut tu);
                    walk_kicked_targets(otherwise, false, &mut ek, &mut eu);
                    // Targets used unconditionally in both branches are required
                    // whether or not the spell was kicked.
                    *uncond |= tu & eu;
                    *kicked |= tk | tu | ek | eu;
                } else {
                    walk_kicked_targets(then, false, kicked, uncond);
                    walk_kicked_targets(otherwise, false, kicked, uncond);
                }
            }
            Effect::May(v) => walk_kicked_targets(v, in_kicked, kicked, uncond),
            Effect::ChooseOne(arms) => {
                for v in arms.iter() {
                    walk_kicked_targets(v, in_kicked, kicked, uncond);
                }
            }
            Effect::ForEachPlayer(x) => walk_kicked_targets(&x.body, in_kicked, kicked, uncond),
            Effect::Modal(m) => {
                for (_, v) in &m.modes {
                    walk_kicked_targets(v, in_kicked, kicked, uncond);
                }
            }
            Effect::ModalPick(p) => {
                for (_, v) in &p.modal.modes {
                    walk_kicked_targets(v, in_kicked, kicked, uncond);
                }
            }
            other => {
                let m = routine::targets::mask(core::slice::from_ref(other));
                if in_kicked {
                    *kicked |= m;
                } else {
                    *uncond |= m;
                }
            }
        }
    }
}

/// Refuses a spell whose targets include one referenced only inside a kicked
/// branch until CR 702.33g conditional target gating exists (`engine:kicked target`).
pub(super) fn check_kicked_targets(b: &Body) -> Result<(), Refusal> {
    if b.targets.is_empty() {
        return Ok(());
    }
    let (mut kicked, mut uncond) = (0u8, 0u8);
    walk_kicked_targets(&b.effects, false, &mut kicked, &mut uncond);
    if (kicked & !uncond) != 0 {
        return Err("engine:kicked target".into());
    }
    Ok(())
}

/// Walks `list` collecting target indexes read outside a gift-promised
/// then-branch (CR 702.174m).
fn walk_gift_targets(list: &[gx_ir::effect::Effect], in_gift: bool, outside: &mut u8) {
    use gx_ir::effect::Effect;
    use gx_ir::flow::Cond;
    for e in list {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                let gift = in_gift || matches!(cond, Cond::GiftPromised);
                if !in_gift && !matches!(cond, Cond::GiftPromised) {
                    *outside |= routine::targets::cond_mask(cond);
                }
                walk_gift_targets(then, gift, outside);
                walk_gift_targets(otherwise, in_gift, outside);
            }
            Effect::May(v) => walk_gift_targets(v, in_gift, outside),
            Effect::ChooseOne(arms) => {
                for v in arms.iter() {
                    walk_gift_targets(v, in_gift, outside);
                }
            }
            Effect::ForEachPlayer(x) => walk_gift_targets(&x.body, in_gift, outside),
            Effect::Modal(m) => {
                for (_, v) in &m.modes {
                    walk_gift_targets(v, in_gift, outside);
                }
            }
            Effect::ModalPick(p) => {
                for (_, v) in &p.modal.modes {
                    walk_gift_targets(v, in_gift, outside);
                }
            }
            other => {
                if !in_gift {
                    *outside |= routine::targets::mask(core::slice::from_ref(other));
                }
            }
        }
    }
}

/// Refuses a gift-only target read outside a gift-promised branch: the slot
/// exists only when the promise was made (CR 702.174m).
pub(super) fn check_gift_targets(b: &Body) -> Result<(), Refusal> {
    let mut gift = 0u8;
    for (i, t) in b.targets.iter().enumerate() {
        if i < 8 && matches!(t.kind, gx_ir::effect::TargetKind::GiftOnly(_)) {
            gift |= 1 << i;
        }
    }
    if gift == 0 {
        return Ok(());
    }
    let mut outside = 0u8;
    walk_gift_targets(&b.effects, false, &mut outside);
    if outside & gift != 0 {
        return Err("compile:gift target outside promise".into());
    }
    Ok(())
}

/// Fills `row`'s targets and spell routine from the spell ability `b`.
pub(super) fn spell_routine(row: &mut Row, b: &Body, st: &Subtypes) -> Result<(), Refusal> {
    if b.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    row.targets = targets(&b.targets, Site::SpellTarget, st)?;
    let r = routine::compile(b, st)?;
    if usize::from(r.targets) > row.targets.len() {
        return Err("compile:target register".into());
    }
    if r.x && !row.x {
        return Err("compile:X without {X}".into());
    }
    if r.reads_group {
        return Err("engine:event group outside batch trigger".into());
    }
    check_kicked_targets(b)?;
    check_gift_targets(b)?;
    row.ops = r.ops;
    row.adds = r.adds;
    row.words = r.words;
    row.regs = r.regs.max(row.targets.len() as u8).max(1);
    spell_modes(row, b)?;
    crate::replace::created_body(b, st, &mut row.created)?;
    Ok(())
}

/// The legs a mana cost's announced parts add (CR 602.2b, 601.2b): one
/// `leg::X_MANA` counting its `{X}` symbols (CR 107.3a, 107.3k), then one
/// `leg::FLEX_PIP` per hybrid or Phyrexian symbol in printed order (CR
/// 107.4e, 107.4f).
pub(super) fn announced(m: &gx_ir::cost::ManaCost, legs: &mut Vec<spell::Leg>) {
    let leg = |kind, n| spell::Leg {
        kind,
        n,
        filter: gx_prog::filter::Filter::ANY,
    };
    if m.x > 0 {
        legs.push(leg(spell::leg::X_MANA, u16::from(m.x)));
    }
    for f in crate::mech::flex_pips(m) {
        legs.push(leg(spell::leg::FLEX_PIP, f.pack()));
    }
}

/// Refuses announced legs the `Activate` frame cannot take: a mana ability
/// announces nothing, resolving inside a payment (CR 605.3b); eight flex
/// symbols fill the frame's choices; a sacrificed power's X takes no second
/// X (CR 107.3a).
pub(super) fn check_announced(legs: &[spell::Leg], mana: bool, paid: bool) -> Result<(), Refusal> {
    let flex = legs
        .iter()
        .filter(|l| l.kind == spell::leg::FLEX_PIP)
        .count();
    if (mana && flex > 0) || flex > super::MAX_FLEX {
        return Err("engine:flex pip in ability cost".into());
    }
    if legs.iter().any(|l| l.kind == spell::leg::X_MANA) && (mana || paid) {
        return Err("engine:activated X".into());
    }
    Ok(())
}

/// "Discard `count` cards at random" (CR 701.9b): any cards, picked at
/// random by the engine; a random discard of only some cards is not built.
fn random_discard(count: u8, f: &Filter) -> Result<spell::Leg, Refusal> {
    if *f != Filter::Any {
        return Err("engine:cost discard at random".into());
    }
    Ok(spell::Leg {
        kind: spell::leg::DISCARD_RANDOM,
        n: u16::from(count),
        filter: gx_prog::filter::Filter::ANY,
    })
}
