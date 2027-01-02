//! `gx-compile::layout::parts::legs`: the cost legs of an activated ability
//! and of an additional or alternative cost (CR 118.3, 602.2b): move, tap,
//! sacrifice, discard, untap and graveyard-exile legs, and the legs an
//! announced mana cost adds (CR 107.3a, 107.4e). Split out of `parts` with no
//! change of behaviour; `parts` re-exports what its callers use.

use gx_ir::cost::{Cost, CostPart, Many, PowerTap, Together};
use gx_ir::effect::{Destination, Mana};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::spell;

use super::super::MAX_FLEX;
use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine;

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

/// A move cost leg (CR 118.3, 602.2b): a permanent the activator controls
/// returns to its owner's hand (CR 400.3) or is exiled (CR 406.2), the
/// activator choosing; or the ability's own source does, one object and no
/// choice (`spell_legs::MOVE_SELF`, `::MOVE_SELF_EXILE`, `::MOVE_SELF_BOTTOM`, CR 602.2b, 608.2h).
/// "Another" is a filter atom the payment reads against the source (CR 109.2);
/// moving more than the source itself, other zones and other destinations stay
/// refused.
pub(crate) fn move_leg(
    set: &ObjSet,
    count: u8,
    to: Destination,
    st: &Subtypes,
) -> Result<spell::Leg, Refusal> {
    if let Some(r) = super::craft_leg::of(set, count, to, st) {
        return r;
    }
    if let Some(r) = yard_leg(set, count, to, st) {
        return r;
    }
    // CR 602.2b: "exile this" / "return this to its owner's hand" moves the
    // source, which the activator chose nothing for; the ability's effect
    // then reads its last-known information (CR 608.2h).
    let own = match to {
        Destination::Hand => Some(gx_prog::spell_legs::MOVE_SELF),
        Destination::Exile => Some(gx_prog::spell_legs::MOVE_SELF_EXILE),
        Destination::LibraryBottom => Some(gx_prog::spell_legs::MOVE_SELF_BOTTOM),
        _ => None,
    };
    if let (ObjSet::One(ObjRef::Source), Some(kind)) = (set, own) {
        if count != 1 {
            return Err("engine:cost move source count".into());
        }
        return Ok(spell::Leg {
            kind,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    // CR 118.3, 602.2b, 406.2, 400.3: exile N cards from your hand, or put one
    // card from your hand on top of your library.
    if let (
        ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: f,
        },
        Destination::Exile | Destination::LibraryTop,
    ) = (set, to)
    {
        if count == 0 || (to == Destination::LibraryTop && count != 1) {
            return Err("engine:cost move hand".into());
        }
        let kind = if to == Destination::Exile {
            gx_prog::spell_legs::EXILE_FROM_HAND
        } else {
            gx_prog::spell_legs::PUT_FROM_HAND_TOP
        };
        return Ok(spell::Leg {
            kind,
            n: u16::from(count),
            filter: filter::compile_with(f, Site::Cost, st, filter::fills::COST)?,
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
        return Err(move_set_reason(set, to).into());
    };
    if count == 0 {
        return Err("engine:cost move battlefield".into());
    }
    Ok(spell::Leg {
        kind: if to == Destination::Hand {
            spell::leg::MOVE
        } else {
            spell::leg::MOVE_EXILE
        },
        n: u16::from(count),
        filter: filter::compile_with(f, Site::Cost, st, filter::fills::COST)?,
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

/// A sacrifice or a tap of X: one leg, the announced X setting how many (CR 107.3a, 602.2b); a
/// sacrifice of "another" stays refused.
fn announced_leg(many: Many, part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    use gx_prog::spell_legs::{
        CRAFT_EXILE, CRAFT_EXILE_X, EXILE_FROM_GRAVEYARD, EXILE_GY_X, REMOVE_COUNTERS_SELF_X,
        SACRIFICE_X, TAP_UNTAPPED_X,
    };
    let l = leg_inner(part, st)?;
    let kind = match (part, l.kind) {
        (CostPart::Sacrifice { .. }, spell::leg::SACRIFICE) => SACRIFICE_X,
        (CostPart::Sacrifice { .. }, _) => return Err("engine:cost sacrifice X".into()),
        (CostPart::Move { .. }, EXILE_FROM_GRAVEYARD) => EXILE_GY_X,
        (CostPart::Move { .. }, CRAFT_EXILE) => CRAFT_EXILE_X,
        (_, spell::leg::TAP_UNTAPPED) => TAP_UNTAPPED_X,
        (_, gx_prog::part::REVEAL) => gx_prog::part::REVEAL_X,
        (_, gx_prog::spell_legs::PAY_ENERGY) => gx_prog::part::PAY_ENERGY_X,
        (_, spell::leg::REMOVE_COUNTERS_SELF) => REMOVE_COUNTERS_SELF_X,
        _ if many == Many::X && !matches!(part, CostPart::RemoveCounters { .. }) => {
            return Err(part_reason(part).into());
        }
        _ => return Err(COUNT.into()),
    };
    if kind == REMOVE_COUNTERS_SELF_X {
        // The number itself rides beside the counter kind, once it is known.
        let least = match many {
            Many::X => 0,
            Many::Least(n) => n,
            Many::All => gx_prog::spell_legs::ALL_COUNTERS,
        };
        let n = l.n & 0xFF00 | u16::from(least);
        return Ok(spell::Leg { kind, n, ..l });
    }
    // CR 601.2b: "one or more" is no 0; only what is given up has room for it.
    let n = match many {
        Many::Least(least) if matches!(kind, EXILE_GY_X | SACRIFICE_X | CRAFT_EXILE_X) => {
            l.n | u16::from(least) << 8
        }
        _ => sole(many).map(|()| l.n)?,
    };
    Ok(spell::Leg { kind, n, ..l })
}

/// The refusal of a number the payment cannot announce.
const COUNT: &str = "engine:announced cost count";

/// CR 601.2b, 107.3a: a number of its own is announced as the X of a card that names no X, from 0 up
/// (the front end asks for the first, `lanes::paid_cast`).
pub(crate) fn sole(many: Many) -> Result<(), Refusal> {
    match many {
        Many::X | Many::Least(0) => Ok(()),
        Many::Least(_) | Many::All => Err(COUNT.into()),
    }
}

/// A sacrifice of a whole set: one `SACRIFICE_ALL` leg with no count (CR
/// 602.2b, 701.21a); "all other" stays refused.
fn sacrifice_all_leg(set: &ObjSet, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    match sacrifice_leg(set, 1, st)? {
        l if l.kind == spell::leg::SACRIFICE => Ok(spell::Leg {
            kind: gx_prog::spell_legs::SACRIFICE_ALL,
            n: 0,
            ..l
        }),
        _ => Err("engine:cost sacrifice all".into()),
    }
}

/// A sacrifice cost's set as a leg (CR 602.2b, 701.5a): "another" drops the
/// source as a candidate, and a set that is anything but the activator's own
/// battlefield permanents is not compiled.
fn sacrifice_leg(set: &ObjSet, count: u16, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    use spell::leg;
    // CR 301.5, 303.4, 701.21a: the object the source is attached to now, when
    // the payer controls it; a leg that tests the attached atom (the engine
    // fills it, `gx-core` `activate::costs`). One object is attached.
    if matches!(set, ObjSet::One(ObjRef::AttachedToSource)) {
        if count != 1 {
            return Err("engine:cost sacrifice".into());
        }
        let host = Filter::SameObject(ObjRef::AttachedToSource);
        return Ok(spell::Leg {
            kind: leg::SACRIFICE,
            n: 1,
            filter: filter::compile_with(&host, Site::Cost, st, filter::fills::COST)?,
        });
    }
    // CR 113.10, 201.5a, 701.21a: the object that gave the ability, when the payer controls it.
    if matches!(set, ObjSet::One(ObjRef::GrantingObject)) && count == 1 {
        return giver_leg(leg::SACRIFICE, st);
    }
    // CR 601.2c, 118.12: a payment's frame holds neither the ability's targets
    // nor its event group, so a leg that names either is not built (#2752).
    match set {
        ObjSet::One(ObjRef::Target(_)) => return Err("engine:cost sacrifice target".into()),
        ObjSet::EventGroup => return Err("engine:cost sacrifice event group".into()),
        ObjSet::Held => return Err("engine:held set".into()),
        _ => {}
    }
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
        filter: filter::compile_with(&rest, Site::Cost, st, filter::fills::COST)?,
    })
}

/// The part of kind `kind` that takes the object that gave the ability, and no other one of its name (CR 113.10,
/// 201.5a, 400.7): as [`Site::Cost`] reads it (`gx-core` `activate::costs::grant`).
fn giver_leg(kind: u8, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    let giver = Filter::SameObject(ObjRef::GrantingObject);
    let fills = filter::fills::COST | gx_prog::filter::needs::EVENT_PLAYER;
    Ok(spell::Leg {
        kind,
        n: 1,
        filter: filter::compile_with(&giver, Site::Cost, st, fills)?,
    })
}

/// Moves every leg that takes the source out of play (sacrifice, return to
/// hand or exile of "this") after every other leg, keeping each group's order
/// (CR 601.2h: the order is the payer's, and a leg that needs the source, such
/// as removing its counters, is payable only before it leaves; when exactly one
/// order pays, no decision is owed, `docs/hld/05-cast-resolve.md`).
pub(crate) fn self_leaving_last(legs: &mut [spell::Leg]) {
    use gx_prog::spell_legs;
    legs.sort_by_key(|l| {
        matches!(
            l.kind,
            spell::leg::SACRIFICE_SELF
                | spell_legs::SACRIFICE_ALL
                | spell_legs::MOVE_SELF
                | spell_legs::MOVE_SELF_EXILE
                | spell_legs::MOVE_SELF_BOTTOM
        )
    });
}

/// The legs of the changes of an activation's mana in `cost` (CR 601.2f, 118.7): each says where in
/// the ability's routine its number, one of `numbers`, is counted. No other cost has such a leg ([`leg`]).
pub(crate) fn mana_changes(
    cost: &Cost,
    numbers: &[spell::CountRead],
) -> Result<Vec<spell::Leg>, Refusal> {
    use spell::leg::{CHANGE_AT, CHANGE_BY_TARGET, CHANGE_TYPE, MANA_CHANGE, MORE};
    let changes = cost.parts.iter().filter_map(|p| match p {
        CostPart::ManaChange { more, colour, by } => Some((*more, *colour, by)),
        _ => None,
    });
    let leg = |((more, colour, by), n): ((bool, Option<Mana>, &Value), &spell::CountRead)| {
        // The type's number is one more than its lane, so that 0 is generic mana.
        let lane = colour.map(|c| crate::casting::pips_of(&[(Some(c), 1)]));
        let lane = lane
            .transpose()?
            .and_then(|p| p.iter().position(|&n| n != 0));
        let of = lane.map_or(0, |l| (l + 1) << CHANGE_TYPE.trailing_zeros());
        let of = u16::try_from(of).ok().filter(|of| of & !CHANGE_TYPE == 0);
        let (Some(of), true) = (of, n.from <= CHANGE_AT) else {
            return Err("engine:activation cost number".into());
        };
        let asks = if routine::asks_the_target(by) {
            CHANGE_BY_TARGET
        } else {
            0
        };
        Ok(spell::Leg {
            kind: MANA_CHANGE,
            n: n.from | of | asks | if more { MORE } else { 0 },
            filter: gx_prog::filter::Filter::ANY,
        })
    };
    changes.zip(numbers).map(leg).collect()
}

/// Notes in the `{X}` leg of `legs` the one colour of mana that `cost` lets be spent on it (CR 107.3a, 106.6).
pub(crate) fn x_of(cost: &Cost, legs: &mut [spell::Leg]) -> Result<(), Refusal> {
    let of = cost.parts.iter().find_map(|p| match p {
        CostPart::XOf(m) => Some(*m),
        _ => None,
    });
    let refused = || Refusal::from("engine:cost part x of a colour");
    let x = legs.iter_mut().find(|l| l.kind == spell::leg::X_MANA);
    // The leg counts at most fifteen symbols beside the colour.
    if x.as_ref()
        .is_some_and(|l| l.n != u16::from(spell::x_symbols(l.n)))
    {
        return Err(refused());
    }
    let Some(m) = of else {
        return Ok(());
    };
    let colour = (m as u8 <= Mana::G as u8).then_some(m as u8);
    let (Some(c), Some(l)) = (colour, x) else {
        return Err(refused());
    };
    l.n = spell::x_leg(spell::x_symbols(l.n), c);
    Ok(())
}

/// Collect evidence `n` (CR 701.59a): exile graveyard cards of total mana value `n` or more.
pub(crate) fn evidence_leg(n: u8) -> spell::Leg {
    spell::Leg {
        kind: gx_prog::spell_legs::COLLECT_EVIDENCE,
        n: u16::from(n),
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// `part` paid with objects that go together as `how` says. The engine looks for up to four of them at a time;
/// a name in common to more than two is no question about each two of them (CR 201.2a).
fn together_leg(part: &CostPart, how: Together, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    use gx_prog::part;
    let (one, total) = match (part, how) {
        (
            CostPart::Announced {
                many: Many::Least(_),
                part,
            },
            Together::ManaValue(n),
        ) => (&**part, Some(n)),
        (_, Together::ManaValue(_)) => return Err("engine:cost of a group".into()),
        _ => (part, None),
    };
    let l = leg_inner(one, st)?;
    let kind = match (l.kind, how) {
        (part::DISCARD, Together::DifferentNames) => part::DISCARD_DIFFERENT,
        (part::DISCARD, Together::SameName) if l.n == 2 => part::DISCARD_SAME,
        (part::SACRIFICE, Together::DifferentNames) => part::SACRIFICE_DIFFERENT,
        (part::EXILE_FROM_ANY_GRAVEYARD, Together::OneOwner) => part::EXILE_FROM_ONE_GRAVEYARD,
        (part::EXILE_FROM_GRAVEYARD, Together::ManaValue(_)) => part::EXILE_GY_VALUE,
        _ => return Err("engine:cost of a group".into()),
    };
    if total.is_none() && !(2..=4).contains(&l.n) {
        return Err("engine:cost of a group".into());
    }
    let n = total.map_or(l.n, u16::from);
    Ok(spell::Leg { kind, n, ..l })
}

/// A part whose objects go together is held beside no other that takes objects, and in no mana ability: a cost
/// with one refuses by name. No card has one.
pub(crate) fn check_group(legs: &[spell::Leg], mana: bool) -> Result<(), Refusal> {
    let group = |l: &&spell::Leg| l.part().takes == gx_prog::part::Takes::Group;
    let takes = legs.iter().filter(|l| l.part().picked()).count();
    if legs.iter().any(|l| group(&l)) && (mana || takes > 1) {
        return Err("engine:cost of a group beside another".into());
    }
    Ok(())
}

/// [`leg_x`] for a site whose engine fills no announced X (an alternative cost,
/// a payment during a resolution): a leg whose filter reads X is refused.
pub(crate) fn leg(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    let l = leg_x(part, st)?;
    if l.filter.reads_x() {
        return Err(filter::NUMBER.into());
    }
    Ok(l)
}

/// One cost part past mana and `{T}` as an engine leg (CR 118.3) at a site that
/// fills the announced X (an activated ability's cost and a spell's required
/// additional cost, CR 107.3a, 601.2b, 602.2b): its filter may compare with X
/// when the leg takes one object, so that castability can name the X that
/// leaves one (CR 601.2c).
pub(crate) fn leg_x(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    let l = leg_inner(part, st)?;
    if l.filter.reads_x() && l.n != 1 {
        return Err(filter::NUMBER.into());
    }
    Ok(l)
}

fn leg_inner(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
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
        CostPart::Unattach(ObjRef::GrantingObject) => giver_leg(gx_prog::part::UNATTACH, st)?,
        CostPart::Announced { many, part } => announced_leg(*many, part, st)?,
        CostPart::Together { part, how } => together_leg(part, *how, st)?,
        CostPart::SacrificeAll { set } => sacrifice_all_leg(set, st)?,
        CostPart::Discard {
            count,
            filter: f,
            random: false,
        } => spell::Leg {
            kind: leg::DISCARD,
            n: u16::from(*count),
            filter: filter::compile_with(f, Site::Cost, st, filter::fills::COST)?,
        },
        CostPart::Discard {
            count, filter: f, ..
        } => random_discard(*count, f, st)?,
        CostPart::PayLife(v) => life_leg(v)?,
        // CR 107.14, 118.3: `n` energy counters off the activator.
        CostPart::PayEnergy(n) => spell::Leg {
            kind: gx_prog::spell_legs::PAY_ENERGY,
            // Mutant: the leg pays nothing.
            n: if crate::toggle::on("energy-cost-pays-nothing") {
                0
            } else {
                u16::from(*n)
            },
            filter: gx_prog::filter::Filter::ANY,
        },
        // CR 118.3, 701.9a: the whole hand, one batch, no decision.
        CostPart::CollectEvidence(n) => evidence_leg(*n),
        CostPart::DiscardHand => spell::Leg {
            kind: gx_prog::spell_legs::DISCARD_HAND,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        },
        // CR 602.2b: a tap of other permanents the activator controls, and
        // CR 702.122a: crew's any-number tap whose power sums to `n`.
        CostPart::TapUntapped { .. } | CostPart::TapPower { .. } | CostPart::UntapTapped { .. } => {
            tap_leg(part, st)?
        }
        // Seam M1-IR2 (M1S-1, M1T-3): built by those lanes.
        // CR 118.3, 602.2b, 400.3, 406.2: return a permanent the activator
        // controls to its owner's hand, or exile it, the activator choosing
        // which. "Another" and a move of the source itself stay refused.
        CostPart::Move { set, count, to } => move_leg(set, *count, *to, st)?,
        // CR 118.3, 602.2b, 122.6: counters put on or removed from the source
        // as a cost. The legs carry the count in bits 0 to 7 and the kind in
        // bits 8 to 15.
        CostPart::PutCountersOnSource { kind, count } => spell::Leg {
            kind: leg::ADD_COUNTERS_SELF,
            n: u16::from(*count) | u16::from(counter_id(*kind, st)?) << 8,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::RemoveCounters {
            from: ObjSet::One(ObjRef::Source),
            counter,
            count: Value::Fixed(n),
        } => remove_self_leg(*counter, *n, st)?,
        // CR 118.3, 602.2b: how many come off each is the payer's choice.
        CostPart::RemoveCounters {
            from:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter,
                },
            counter,
            count: Value::Fixed(n),
        } => remove_among_leg(filter, *counter, *n, st)?,
        CostPart::RemoveCounters { .. } => return Err("engine:cost remove counters".into()),
        // CR 606.4: loyalty legs (M1P-9); M1P-0b: the additional-cost lane's.
        CostPart::Loyalty(_) | CostPart::LoyaltyX => routine::m1p::loyalty::cost_leg(part)?,
        CostPart::GetCounters { counter, count } => get_leg(*counter, *count)?,
        CostPart::Blight(_)
        | CostPart::RemoveCountersFrom { .. }
        | CostPart::PutCountersOn { .. } => kw_leg(part, st)?,
        CostPart::MoveAll { set, to } => move_all_leg(set, *to, st)?,
        CostPart::OneOf(opts) => forage_leg(opts, st)?,
        CostPart::Behold(f, n) => behold_leg(f, (gx_prog::part::BEHOLD, *n), st)?,
        CostPart::OwnOrWarped(f) => behold_leg(f, (gx_prog::part::OWN_OR_WARPED, 1), st)?,
        // CR 701.20a: any number of them is none at least.
        CostPart::RevealCards { count, filter } => reveal_leg(*count, filter, st)?,
        other => return Err(part_reason(other).into()),
    })
}

/// A cost of counters removed from the source (CR 118.3, 602.2b, 122.6): the
/// count in bits 0 to 7 of the leg's `n` and the kind in bits 8 to 15; no kind
/// named is counters of any kind (CR 122.1), one or two: the engine asks for so many kinds.
fn remove_self_leg(
    counter: Option<gx_ir::effect::Counter>,
    n: i32,
    st: &Subtypes,
) -> Result<spell::Leg, Refusal> {
    let count = u8::try_from(n)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| "compile:counter count".to_owned())?;
    let kind = match counter {
        Some(c) => counter_id(c, st)?,
        None if count <= 2 => gx_prog::filter::atom::ANY_COUNTER,
        None => return Err("engine:cost remove counters any kind".into()),
    };
    Ok(spell::Leg {
        kind: spell::leg::REMOVE_COUNTERS_SELF,
        n: u16::from(count) | u16::from(kind) << 8,
        filter: gx_prog::filter::Filter::ANY,
    })
}

/// Counters that the payer gets (CR 118.3, 122.1f): how many in the low byte, their kind in the high one.
fn get_leg(counter: gx_ir::effect::Counter, count: u8) -> Result<spell::Leg, Refusal> {
    let kind = crate::routine::counter::seat_of(counter)?;
    Ok(spell::Leg {
        kind: gx_prog::spell_legs::GET_COUNTERS,
        n: u16::from(count) | u16::from(kind) << 8,
        filter: gx_prog::filter::Filter::ANY,
    })
}

/// A behold or reveal cost (CR 701.4a, 702.57b): `n` beheld objects, each a
/// permanent the payer controls or a card in their hand, or what else the part `kind` picks (`gx-core`
/// `activate::costs`).
fn behold_leg(f: &Filter, (kind, n): (u8, u8), st: &Subtypes) -> Result<spell::Leg, Refusal> {
    // Wrong compile (CR 701.4a): one object is enough.
    let n = if crate::toggle::on("behold-several-is-one") {
        1
    } else {
        n
    };
    Ok(spell::Leg {
        kind,
        n: n.into(),
        filter: filter::compile(f, Site::Other, st)?,
    })
}

/// A blight cost or a counter removal from a chosen permanent; any other part is
/// the census reason of its variant.
fn kw_leg(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    match part {
        CostPart::Blight(n) if *n > 0 => {
            let creature = Filter::Type(gx_ir::filter::CardType::Creature);
            put_minus_leg(&creature, *n, st)
        }
        // CR 118.3, 122.6: "put a -1/-1 counter on a creature you control". The part puts no other kind.
        CostPart::PutCountersOn {
            filter: f,
            counter,
            count,
        } if counter_id(*counter, st)? == routine::counter::MINUS_ONE => {
            put_minus_leg(f, *count, st)
        }
        CostPart::RemoveCountersFrom {
            filter: f,
            counter,
            count,
        } => remove_from_leg(f, *counter, *count, st),
        other => Err(part_reason(other).into()),
    }
}

/// `n` -1/-1 counters on one permanent of the filter that the payer controls: a blight (CR 701.68a), whose
/// keyword no rule or trigger hears apart from its counters, and the same cost in words (CR 118.3).
fn put_minus_leg(f: &Filter, n: u8, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    Ok(spell::Leg {
        kind: gx_prog::spell_legs::BLIGHT,
        n: u16::from(n),
        filter: filter::compile_with(f, Site::Cost, st, filter::fills::COST)?,
    })
}

/// `n` cards of the payer's hand shown to every player (CR 701.20a); 0 is any number, which only a price as
/// a permanent enters may have (`crate::enter`).
fn reveal_leg(n: Option<u8>, f: &Filter, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    Ok(spell::Leg {
        kind: gx_prog::part::REVEAL,
        n: n.map_or(0, u16::from),
        filter: filter::compile(f, Site::Other, st)?,
    })
}

/// Every card of the payer's graveyard that passes the filter, exiled at once (CR 118.3, 406.2).
fn move_all_leg(set: &ObjSet, to: Destination, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    let one = yard_leg(set, 1, to, st);
    match one.unwrap_or_else(|| Err(move_set_reason(set, to).into()))? {
        // Wrong compile (scenario mutant): one card of it.
        l if crate::toggle::on("whole-graveyard-is-one-card") => Ok(l),
        l if l.kind == gx_prog::spell_legs::EXILE_FROM_GRAVEYARD => Ok(spell::Leg {
            kind: gx_prog::part::EXILE_GRAVEYARD,
            n: 0,
            ..l
        }),
        _ => Err("engine:cost move all".into()),
    }
}

/// A cost of removing counters from one permanent the payer controls and
/// chooses (CR 118.3, 602.2b, 122.8). The amount rides in bits 0 to 7 of `n`
/// and the kind in bits 8 to 15; counters of any kind are one counter only, as
/// the engine takes the kind itself.
fn remove_from_leg(
    f: &Filter,
    counter: Option<gx_ir::effect::Counter>,
    count: u8,
    st: &Subtypes,
) -> Result<spell::Leg, Refusal> {
    let kind = match counter {
        Some(c) => counter_id(c, st)?,
        None if count == 1 => gx_prog::filter::atom::ANY_COUNTER,
        None => return Err("engine:cost remove counters any kind".into()),
    };
    if count == 0 {
        return Err("compile:counter count".into());
    }
    Ok(spell::Leg {
        kind: gx_prog::spell_legs::REMOVE_COUNTERS_FROM,
        n: u16::from(count) | u16::from(kind) << 8,
        filter: filter::compile_with(f, Site::Cost, st, filter::fills::COST)?,
    })
}

/// A cost of removing `count` counters from among the permanents of `f` (CR 118.3, 602.2b), packed as
/// [`remove_from_leg`] packs its own.
fn remove_among_leg(
    f: &Filter,
    counter: Option<gx_ir::effect::Counter>,
    count: i32,
    st: &Subtypes,
) -> Result<spell::Leg, Refusal> {
    let kind = match counter {
        Some(c) => counter_id(c, st)?,
        None => gx_prog::filter::atom::ANY_COUNTER,
    };
    let count = u8::try_from(count).ok().filter(|&n| n != 0);
    let count = count.ok_or("compile:counter count")?;
    Ok(spell::Leg {
        kind: gx_prog::part::REMOVE_COUNTERS_AMONG,
        n: u16::from(count) | u16::from(kind) << 8,
        filter: filter::compile_with(f, Site::Cost, st, filter::fills::COST)?,
    })
}

/// Whether the choice of costs `opts` is a forage (CR 701.61a): the permanent given up is a Food.
pub(crate) fn is_forage(opts: &[gx_ir::cost::Cost], st: &Subtypes) -> bool {
    use gx_ir::filter::Filter;
    let food = |f: &Filter| match f {
        Filter::AllOf(v) => v.contains(&Filter::Subtype("Food".into())),
        _ => false,
    };
    let gives = opts.iter().flat_map(|o| &o.parts).any(|p| {
        matches!(p, CostPart::Sacrifice { set: ObjSet::Zone { filter, .. }, .. } if food(filter))
    });
    gives && forage_leg(opts, st).is_ok()
}

/// A forage cost (CR 701.61a, 118.8): one of exiling `n` cards from your
/// graveyard or sacrificing one permanent, in either order, as `gx-front`
/// lowers it. Any other choice of costs stays refused.
fn forage_leg(opts: &[gx_ir::cost::Cost], st: &Subtypes) -> Result<spell::Leg, Refusal> {
    let bad = || "engine:cost choice".to_owned();
    let one = |c: &gx_ir::cost::Cost| match &c.parts[..] {
        [p] => Some(p.clone()),
        _ => None,
    };
    let pair = match opts {
        [a, b] => one(a).zip(one(b)),
        _ => None,
    };
    let ((
        CostPart::Move {
            set: yard,
            count,
            to: Destination::Exile,
        },
        CostPart::Sacrifice { set, count: 1 },
    )
    | (
        CostPart::Sacrifice { set, count: 1 },
        CostPart::Move {
            set: yard,
            count,
            to: Destination::Exile,
        },
    )) = pair.as_ref().map(|(a, b)| (a, b)).ok_or_else(bad)?
    else {
        return Err(bad());
    };
    let own_yard = matches!(
        yard,
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: Some(PlayerSet::One(PlayerRef::You)),
            ..
        }
    );
    let food = sacrifice_leg(set, 1, st)?;
    if !own_yard || *count == 0 || food.kind != spell::leg::SACRIFICE {
        return Err(bad());
    }
    Ok(spell::Leg {
        kind: gx_prog::spell_legs::FORAGE,
        n: u16::from(*count),
        ..food
    })
}

/// A tap leg; the X one takes the announced X, no mana symbol showing it (CR 107.3a).
fn tap_leg(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    let (kind, n, set, another) = match part {
        CostPart::TapUntapped { count, set } => {
            (spell::leg::TAP_UNTAPPED, u16::from(*count), set, false)
        }
        // CR 701.26b: tapped permanents become untapped.
        CostPart::UntapTapped { count, set } => {
            (gx_prog::part::UNTAP, u16::from(*count), set, false)
        }
        CostPart::TapPower { power, set, of } => {
            let kind = match of {
                // Test-only wrong compiles: crew's leg, which counts a crewing bonus.
                PowerTap::Saddle if crate::toggle::on("saddle-takes-crew-bonus") => {
                    spell::leg::TAP_POWER
                }
                PowerTap::Neither if crate::toggle::on("power-tap-is-crew") => {
                    spell::leg::TAP_POWER
                }
                PowerTap::Crew => spell::leg::TAP_POWER,
                PowerTap::Saddle => gx_prog::spell_legs::TAP_POWER_SADDLE,
                PowerTap::Neither => gx_prog::spell_legs::TAP_POWER_PLAIN,
            };
            (kind, u16::from(*power), set, true)
        }
        _ => return Err("engine:cost part other".into()),
    };
    Ok(spell::Leg {
        kind,
        n,
        filter: tap_set(set, another, st)?,
    })
}

/// The census reason of a cost part no leg is built for, named by its variant.
pub(crate) fn part_reason(part: &CostPart) -> &'static str {
    match part {
        CostPart::Mana(_) => "engine:cost part mana",
        CostPart::Tap => "engine:cost part tap",
        CostPart::Untap => "engine:cost part untap",
        CostPart::Exert => "engine:cost part exert",
        CostPart::TapHost => "engine:cost part tap host",
        CostPart::Unattach(_) => "engine:cost part unattach",
        CostPart::Announced { part, .. } | CostPart::Together { part, .. } => part_reason(part),
        CostPart::Sacrifice { .. } | CostPart::SacrificeAll { .. } => "engine:cost part sacrifice",
        CostPart::Discard { .. } => "engine:cost part discard",
        CostPart::DiscardHand => "engine:cost part discard hand",
        CostPart::RevealHand => "engine:cost part reveal hand",
        CostPart::PayLife(_) => "engine:cost part life",
        CostPart::PayEnergy(_) | CostPart::PayEnergyValue(_) => "engine:cost part energy",
        CostPart::PayEnergyAnyAmount | CostPart::PayEnergyOneOrMore => {
            "engine:cost part energy any amount"
        }
        CostPart::RemoveCounters { .. } => "engine:cost part remove counters",
        CostPart::TapUntapped { .. } => "engine:cost part tap untapped",
        CostPart::TapPower { .. } => "engine:cost part tap power",
        CostPart::OneOf(_) => "engine:cost part one of",
        CostPart::ManaAnyNumberOfTimes(_) => "engine:cost part any amount",
        CostPart::ManaCostOf(_) => "engine:cost part mana cost of",
        CostPart::ManaCounted { .. } => "engine:cost part counted mana",
        CostPart::Helped { .. } => "engine:mana with helpers",
        CostPart::ManaChange { .. } | CostPart::LeastX(_) => "engine:activation cost number",
        CostPart::XOf(_) => "engine:cost part x of a colour",
        _ => "engine:cost part other",
    }
}

/// Why a move of `set` to `to` is not a leg: the set's kind, for the census.
pub(crate) fn move_set_reason(set: &ObjSet, to: Destination) -> &'static str {
    match (set, to) {
        (_, Destination::Hand | Destination::Exile) => match set {
            ObjSet::One(ObjRef::Source) => "engine:cost move source",
            ObjSet::One(ObjRef::Target(_)) => "engine:cost move target",
            ObjSet::Zone {
                zone: Zone::Hand, ..
            } => "engine:cost move hand set",
            ObjSet::Zone {
                zone: Zone::Battlefield,
                ..
            } => "engine:cost move battlefield",
            _ => "engine:cost move set",
        },
        _ => "engine:cost move destination",
    }
}

/// A life cost as a leg (CR 119.4): a fixed number; CR 903.4, 903.4f the
/// colours in the activator's commanders' colour identity, which the engine
/// pays from the seat's identity (`gx-core::control::activate::costs::
/// identity_life`); half the activator's life rounded up (CR 107.1a), read
/// as the cost is paid; or the announced X. Any other amount is refused.
fn life_leg(v: &Value) -> Result<spell::Leg, Refusal> {
    use gx_ir::arith::Expr;
    let any = |kind, n| spell::Leg {
        kind,
        n,
        filter: gx_prog::filter::Filter::ANY,
    };
    match v {
        Value::Fixed(n) => Ok(any(
            spell::leg::LIFE,
            u16::try_from(*n).map_err(|_| "compile:life".to_owned())?,
        )),
        Value::Expr(e) if **e == Expr::IdentityColours(PlayerRef::You) => {
            Ok(any(spell::leg::LIFE_IDENTITY, 0))
        }
        v if is_half_life(v) => Ok(any(gx_prog::spell_legs::LIFE_HALF, 0)),
        // CR 107.3a: as much as the X that is announced.
        Value::X => Ok(any(gx_prog::spell_legs::LIFE_X, 1)),
        _ => Err("engine:cost life activation".into()),
    }
}

/// Whether `v` is "half your life, rounded up" (CR 107.1a, 119.4): the one
/// life amount besides a fixed number and the identity count a cost pays.
pub(crate) fn is_half_life(v: &Value) -> bool {
    use gx_ir::arith::{Expr, Round};
    let Value::Expr(e) = v else { return false };
    matches!(
        &**e,
        Expr::Div(Value::Expr(l), Value::Fixed(2), Round::Up)
            if **l == Expr::Life(PlayerRef::You)
    )
}

/// The counter id a [`gx_ir::effect::Counter`] names (CR 122.1), as an
/// activation cost's counter word reads it.
fn counter_id(c: gx_ir::effect::Counter, st: &Subtypes) -> Result<u8, Refusal> {
    routine::counter::of(c, st)
}

/// The legs a mana cost's announced parts add (CR 602.2b, 601.2b): one
/// `leg::X_MANA` counting its `{X}` symbols (CR 107.3a, 107.3k), then one
/// `leg::FLEX_PIP` per hybrid or Phyrexian symbol in printed order (CR
/// 107.4e, 107.4f).
pub(crate) fn announced(m: &gx_ir::cost::ManaCost, legs: &mut Vec<spell::Leg>) {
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

/// "X can't be 0" ([`CostPart::LeastX`]) as the high byte of the leg the X is announced for
/// ([`gx_prog::spell_legs::least_x`]; CR 107.3a, 601.2b, 602.2b).
pub(crate) fn least_x(parts: &[CostPart], legs: &mut [spell::Leg]) -> Result<(), Refusal> {
    let least = parts.iter().find_map(|p| match p {
        CostPart::LeastX(n) => Some(*n),
        _ => None,
    });
    let Some(least) = least else { return Ok(()) };
    let takes = |l: &&mut spell::Leg| {
        matches!(
            l.kind,
            spell::leg::X_MANA | gx_prog::spell_legs::SACRIFICE_X
        ) && l.n >> 8 == 0
    };
    let l = legs.iter_mut().find(takes).ok_or(COUNT)?;
    l.n |= u16::from(least) << 8;
    Ok(())
}

/// Refuses announced legs the `Activate` frame cannot take: a mana ability
/// announces a number of its source's counters alone, inside a payment (CR 605.3b); eight flex
/// symbols fill the frame's choices; a sacrificed power's X takes no second
/// X (CR 107.3a).
pub(crate) fn check_announced(legs: &[spell::Leg], mana: bool, paid: bool) -> Result<(), Refusal> {
    let flex = legs
        .iter()
        .filter(|l| l.kind == spell::leg::FLEX_PIP)
        .count();
    if (mana && flex > 0) || flex > MAX_FLEX {
        return Err("engine:flex pip in ability cost".into());
    }
    super::super::paid::second_off_stack(legs, mana)?;
    // CR 107.3a: a tap of X announces too, so neither has one.
    let announces = |l: &spell::Leg| {
        l.part().announced()
            || matches!(
                l.kind,
                spell::leg::X_MANA | gx_prog::spell_legs::REMOVE_COUNTERS_SELF_X
            )
    };
    // CR 107.3a: the one X of the ability is the number removed or one announced, never both.
    let counters = |l: &spell::Leg| l.kind == gx_prog::spell_legs::REMOVE_COUNTERS_SELF_X;
    let two = legs.iter().any(gx_prog::spell_legs::takes_all_counters)
        && legs.iter().filter(|l| announces(l)).count() > 1;
    if legs.iter().any(counters) && (paid || two) {
        return Err(COUNT.into());
    }
    // CR 605.3b, 122.1: of a mana ability the counters alone, which no other cost can want.
    let alone = legs.iter().filter(|l| announces(l)).all(counters);
    if legs.iter().any(announces) && (mana && !alone || paid) {
        return Err("engine:activated X".into());
    }
    Ok(())
}

/// "Discard `count` cards at random" (CR 701.9b): cards of the filter, picked
/// at random by the engine from the hand's passing cards (`gx-core`
/// `activate::costs::random`).
pub(crate) fn random_discard(count: u8, f: &Filter, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    Ok(spell::Leg {
        kind: spell::leg::DISCARD_RANDOM,
        n: u16::from(count),
        filter: filter::compile_with(f, Site::Cost, st, filter::fills::COST)?,
    })
}

/// The leg that lets the payer of the mana part `part` tap permanents to help, where it says so (CR 701.67a): for
/// each generic mana one untapped artifact or creature they control. Other helpers, or symbols that are settled
/// only as the cost is paid, are refused.
pub(crate) fn helpers(part: &CostPart) -> Result<Option<spell::Leg>, Refusal> {
    let CostPart::Helped { mana, by } = part else {
        return Ok(None);
    };
    let kind = |t| Filter::Type(t);
    let who = Filter::AllOf(vec![
        Filter::AnyOf(vec![
            kind(gx_ir::filter::CardType::Artifact),
            kind(gx_ir::filter::CardType::Creature),
        ]),
        Filter::Controller(Relation::You),
    ]);
    let n = super::super::pips(mana)[spell::GENERIC];
    // CR 107.3a: each generic mana of the X counts, but not beside a number.
    let (kind, n) = match (n, mana.x) {
        (0, x) if x != 0 => (gx_prog::spell_legs::HELPED_X, x),
        (n, 0) if n != 0 => (gx_prog::spell_legs::HELPED, n),
        _ => return Err(part_reason(part).into()),
    };
    if *by != who || !mana.flex.is_empty() {
        return Err(part_reason(part).into());
    }
    Ok(Some(spell::Leg {
        kind,
        n: n.into(),
        filter: gx_prog::filter::Filter::ANY,
    }))
}

/// [`helpers`] of the mana part `part` of an ability, which may also let a creature be tapped for each mana that it
/// costs (CR 602.2b), where that is generic mana alone.
pub(crate) fn ability_helpers(part: &CostPart) -> Result<Option<spell::Leg>, Refusal> {
    let whole = Filter::AllOf(vec![
        Filter::Type(gx_ir::filter::CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    match part {
        CostPart::Helped { mana, by } if *by == whole => {
            let mut pips = super::super::pips(mana);
            let generic = std::mem::take(&mut pips[spell::GENERIC]);
            if generic == 0 || pips != [0; 8] || mana.x != 0 || !mana.flex.is_empty() {
                return Err(part_reason(part).into());
            }
            Ok(Some(spell::Leg {
                kind: gx_prog::spell_legs::HELPED,
                n: gx_prog::spell_legs::EACH_MANA,
                filter: gx_prog::filter::Filter::ANY,
            }))
        }
        _ => helpers(part),
    }
}

/// [`helpers`] of `part` beside the other leg `leg` of the cost, which has room for one.
pub(crate) fn with_helpers(
    leg: Option<spell::Leg>,
    part: &CostPart,
) -> Result<Option<spell::Leg>, Refusal> {
    match (leg, helpers(part)?) {
        (Some(_), Some(_)) => Err(part_reason(part).into()),
        (one, other) => Ok(one.or(other)),
    }
}

/// [`leg_x`] of a part among all the `parts` of an activation cost, or the leg of a part that only such a cost
/// has: `{Q}` untaps the source, so the source is not
/// tapped for a part that untaps others (CR 107.6, 601.2h, 701.26b).
pub(crate) fn leg_among(
    part: &CostPart,
    parts: &[CostPart],
    st: &Subtypes,
) -> Result<spell::Leg, Refusal> {
    // Test-only wrong compile: the source is a candidate still.
    let apart =
        parts.contains(&CostPart::Untap) && !crate::toggle::on("untap-takes-the-source-twice");
    match part {
        CostPart::Untap => Ok(untap_leg()),
        CostPart::Exert => Ok(exert_leg()),
        CostPart::TapHost => Ok(tap_host_leg()),
        CostPart::UntapTapped {
            count,
            set:
                ObjSet::Zone {
                    zone,
                    players,
                    filter,
                },
        } if apart => {
            let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
            let set = ObjSet::Zone {
                zone: *zone,
                players: *players,
                filter: Filter::AllOf(vec![filter.clone(), other]),
            };
            leg_x(&CostPart::UntapTapped { count: *count, set }, st)
        }
        _ => leg_x(part, st),
    }
}

/// `{Q}` (CR 107.6): untap the source as a cost, no decision.
fn untap_leg() -> spell::Leg {
    spell::Leg {
        kind: gx_prog::spell_legs::UNTAP_SELF,
        n: 1,
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// "Exert this" (CR 701.43a): the source is exerted as a cost, no decision.
fn exert_leg() -> spell::Leg {
    spell::Leg {
        kind: gx_prog::spell_legs::EXERT_SELF,
        n: 1,
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// "Tap enchanted creature" (CR 701.26a): the permanent the source is attached to.
fn tap_host_leg() -> spell::Leg {
    spell::Leg {
        kind: gx_prog::spell_legs::TAP_HOST,
        n: 0,
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// `{Q}` beside `{T}` (a cost that taps then untaps the source) and `{Q}` in a
/// mana ability are not built: they refuse by name. "Exert this" in a mana
/// ability's cost is built (CR 605.1a, 701.43a): it is paid like any cost part.
pub(crate) fn check_untap(legs: &[spell::Leg], tap: bool, mana: bool) -> Result<(), Refusal> {
    if !legs
        .iter()
        .any(|l| l.kind == gx_prog::spell_legs::UNTAP_SELF)
    {
        return Ok(());
    }
    if tap {
        return Err("engine:cost untap with tap".into());
    }
    if mana {
        return Err("engine:cost untap in a mana ability".into());
    }
    Ok(())
}

/// A counter of no named kind off a permanent its payer picks keeps that permanent in the word of the cost plan
/// where a part that counts higher than a nibble, or adds up, keeps its number (`gx-core`
/// `activate::costs`, `PICKS_AT`): a cost with both refuses by name. No card has one. One that takes counters from
/// among permanents keeps it there too; it is paid before the source goes, which can hold some of them, and no
/// `mana` ability has it: the payment search does not know what those counters are worth to another cost.
pub(crate) fn check_counter_pick(legs: &[spell::Leg], mana: bool) -> Result<(), Refusal> {
    use gx_prog::part::{Does, Takes};
    let unnamed = |l: &spell::Leg| {
        let p = l.part();
        p.does == Does::Take
            && p.takes == Takes::Pick
            && l.n >> 8 == u16::from(gx_prog::filter::atom::ANY_COUNTER)
            || p.among()
    };
    let counts = |l: &spell::Leg| match l.part().takes {
        Takes::PickX => true,
        Takes::Sum => !l.part().among(),
        Takes::Pick => l.n > 15 && l.part().does != Does::Take,
        _ => false,
    };
    if legs.iter().any(unnamed) && legs.iter().any(counts) {
        return Err("engine:cost counter pick with a counted part".into());
    }
    let among = |l: &spell::Leg| l.part().among();
    if mana && legs.iter().any(among) {
        return Err("engine:counters among in a mana ability".into());
    }
    let gone = legs.iter().skip_while(|l| !l.part().gives_source());
    if gone.into_iter().any(among) {
        return Err("engine:counters among after its source".into());
    }
    Ok(())
}

/// "Exile N cards from your graveyard" or "return N cards from your graveyard
/// to your hand" (CR 118.3, 602.2b, 406.2, 400.3): the activator's own
/// graveyard, or any for an exile "from a graveyard", the activator choosing each card; a card the filter names
/// the source of ("another") reads the source at payment. `None` when the set is not a
/// graveyard, so the caller reads it as any other move.
pub(crate) fn yard_leg(
    set: &ObjSet,
    count: u8,
    to: Destination,
    st: &Subtypes,
) -> Option<Result<spell::Leg, Refusal>> {
    let ObjSet::Zone {
        zone: Zone::Graveyard,
        players,
        filter: f,
    } = set
    else {
        return None;
    };
    let any = *players == Some(PlayerSet::All) && to == Destination::Exile;
    let own = any || *players == Some(PlayerSet::One(PlayerRef::You));
    let kind = match to {
        // CR 406.2: "exile a card from a graveyard", whosever it is.
        Destination::Exile if any && !crate::toggle::on("any-graveyard-is-yours") => {
            gx_prog::part::EXILE_FROM_ANY_GRAVEYARD
        }
        Destination::Exile => gx_prog::spell_legs::EXILE_FROM_GRAVEYARD,
        Destination::Hand => gx_prog::spell_legs::RETURN_FROM_GRAVEYARD,
        _ => return Some(Err("engine:cost move graveyard destination".into())),
    };
    if !own || count == 0 {
        return Some(Err(if own {
            "engine:cost move graveyard"
        } else {
            "engine:cost move other graveyard"
        }
        .into()));
    }
    Some(
        filter::compile_with(f, Site::Cost, st, filter::fills::COST).map(|filter| spell::Leg {
            kind,
            n: u16::from(count),
            filter,
        }),
    )
}
