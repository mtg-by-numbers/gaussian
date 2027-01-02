//! `gx-compile::layout::granted`: the triggered and activated abilities a
//! static or an effect grants (CR 113.10, 113.10a, 613.1f).
//!
//! A static "objects have '<ability>'" compiles its granted ability as an
//! ordinary trigger or ability row, kept in a list beside the card's printed
//! ones ([`compile`]); the static's layer-6
//! [`Op::GrantTrigger`](crate::statics::Op::GrantTrigger) or
//! [`Op::GrantActivated`](crate::statics::Op::GrantActivated) names it. At
//! the end of the card's compile [`finish`] appends the rows after the
//! printed ones (and their words, modes, token and effect tables with them,
//! so every per-row table lines up) and rebases each part onto its list. The
//! program serves a granted row by its routine only (`Row::own_triggers`,
//! `Row::granted_abilities`): its source is the object it was granted to,
//! and its controller that object's controller (CR 113.7, 602.2, 603.3a).

use super::trigger::trigger_row_with;
use super::{AbilityRow, Row, TriggerRow, ability_row, paid, trigger_row};
use crate::effects::Table;
use crate::filter::{Refusal, Subtypes};
use crate::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::change::Change;
use gx_ir::cost::CostPart;
use gx_ir::effect::Body;
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::rule::{Happening, Rule};
use gx_prog::spell::MAX_TRIGGERS;

/// Maximum granted static abilities compiled onto one face.
pub const MAX_GRANTED_STATICS: usize = 8;

/// A granted ability's row.
#[derive(Clone, Debug)]
enum Kind {
    /// A triggered ability (CR 603.1).
    Trigger(Box<TriggerRow>),
    /// An activated ability (CR 602.1), a mana ability among them (605.1a).
    Activated(Box<AbilityRow>),
    /// A static ability (CR 113.10, 613.1f).
    Static(Box<crate::statics::StaticRow>),
}

/// One granted ability, compiled: its row and its per-row tables.
#[derive(Clone, Debug)]
pub struct Granted {
    /// Its row.
    row: Kind,
    /// Its continuous-effect table.
    effects: Table,
    /// The token faces its routine creates.
    tokens: Vec<crate::tokens::Face>,
}

/// Compiles the ability a static or an effect grants onto `list` and returns
/// the layer-6 ops that name it: each its index among the list's rows of its
/// kind. A triggered ability and an activated ability compile. A mana ability
/// with a choice of mana types is one ability per type, and a cost paid one way
/// of several one per way, as a printed one is ([`super::several`]), so it
/// returns one op for each; any other ability returns one. Any other kind refuses by name. A
/// leaves-the-battlefield trigger compiles too: it looks back (CR 603.10a)
/// through the pre-batch index, which the engine proves for a granted row in
/// `gx-core/tests/granted_leaves_trigger.rs`.
/// Compiles a granted `Keyword::Annihilator(n)` into `list`, reusing an
/// identical granted trigger row already in `list` so multi-target per-player
/// effects share one routine id while still attaching a separate CE per target.
fn grant_annihilator(n: u8, list: &mut Vec<Granted>) -> Result<Vec<Op>, Refusal> {
    let tr = if crate::toggle::on("annihilator-grant-dropped") {
        TriggerRow {
            ops: crate::routine::assemble_text("RET")?,
            regs: 1,
            ..TriggerRow::default()
        }
    } else {
        crate::mech::annihilator::trigger_row(n)?
    };
    grant_keyword_trigger(tr, list)
}

/// Grants the myriad trigger (CR 702.116a, 113.10): the same row a printed
/// one has, whose source is the grantee (CR 113.10b).
fn grant_myriad(list: &mut Vec<Granted>) -> Result<Vec<Op>, Refusal> {
    let tr = if crate::toggle::on("myriad-grant-dropped") {
        TriggerRow {
            ops: crate::routine::assemble_text("RET")?,
            regs: 1,
            ..TriggerRow::default()
        }
    } else {
        crate::mech::myriad::trigger_row()?
    };
    grant_keyword_trigger(tr, list)
}

/// Appends the granted trigger row `tr` of a keyword to `list`, or names an
/// identical row already there.
fn grant_keyword_trigger(tr: TriggerRow, list: &mut Vec<Granted>) -> Result<Vec<Op>, Refusal> {
    let mut trig_idx = 0u8;
    for g in list.iter() {
        if let Kind::Trigger(existing) = &g.row {
            if existing.on == tr.on
                && existing.seat == tr.seat
                && existing.this == tr.this
                && existing.ops == tr.ops
                && existing.words == tr.words
                && g.effects.is_empty()
                && g.tokens.is_empty()
            {
                return Ok(vec![Op::GrantTrigger(trig_idx)]);
            }
            trig_idx = trig_idx.checked_add(1).ok_or("engine:granted triggers")?;
        }
    }
    list.push(Granted {
        row: Kind::Trigger(Box::new(tr)),
        effects: Table::new(),
        tokens: Vec::new(),
    });
    Ok(vec![Op::GrantTrigger(trig_idx)])
}

/// Grants an ability its card works from a graveyard (CR 113.6b, 613.1f): the activated `row`,
/// marked granted, with its effect table. Encore at the grantee's own mana cost
/// ([`crate::mech::encore::granted`], CR 702.141a, 118.6), or unearth
/// ([`crate::cycling::unearth::granted`], CR 702.84a).
fn grant_yard(
    (row, effects): (AbilityRow, Table),
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    grant_row((row, Vec::new(), effects), list)
}

/// [`grant_yard`] for a row with its tokens too.
fn grant_row(
    (row, tokens, effects): (AbilityRow, Vec<crate::tokens::Face>, Table),
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    let k = list
        .iter()
        .filter(|g| matches!(g.row, Kind::Activated(_)))
        .count();
    let k = u8::try_from(k).map_err(|_| "engine:granted triggers")?;
    list.push(Granted {
        row: Kind::Activated(Box::new(row)),
        effects,
        tokens,
    });
    Ok(vec![Op::GrantActivated(k)])
}

/// Grants `Keyword::Equip` or `Keyword::EquipWhere` as an activated ability
/// of the grantee (CR 702.6a, 702.6c, 113.10a, 613.1f).
fn grant_equip(
    cost: &gx_ir::cost::Cost,
    target: Option<&gx_ir::filter::Filter>,
    once_each_turn: bool,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    let row = crate::mech::equip_row(cost, target, once_each_turn, st)?;
    let k = list
        .iter()
        .filter(|g| matches!(g.row, Kind::Activated(_)))
        .count();
    let k = u8::try_from(k).map_err(|_| "engine:granted triggers")?;
    list.push(Granted {
        row: Kind::Activated(Box::new(row)),
        effects: Table::new(),
        tokens: Vec::new(),
    });
    Ok(vec![Op::GrantActivated(k)])
}

/// The ways to cast a card that may be given to it (CR 613.1f): flashback at its own mana cost or a written one (CR 702.34a),
/// retrace (702.81a), jump-start (702.133a), or its own mana cost from its owner's graveyard (601.3). `None`
/// for any other. The spell keeps nothing of the ability, so a cost written in it could not be read once the
/// card is on the stack: refused.
fn way(c: &Casting) -> Option<Result<gx_prog::casting::Casting, Refusal>> {
    use gx_prog::casting::flag;
    let by = |flags| gx_prog::casting::Casting {
        flags,
        ..Default::default()
    };
    Some(match c {
        Casting::Flashback(gx_ir::casting::FlashCost::Printed) => {
            Ok(by(flag::FLASHBACK | flag::PRINTED))
        }
        // CR 118.9, 702.34a: a written cost is kept with the record, as a cost given to a spell is, and the cast
        // frame says where it stands.
        Casting::Flashback(gx_ir::casting::FlashCost::Mana(m)) => {
            crate::casting::pips_of(m).map(|pips| gx_prog::casting::Casting {
                // Wrong compile (scenario mutant, CR 118.9): the written cost is {0}.
                pips: if crate::toggle::on("granted-flashback-cost-free") {
                    [0; 8]
                } else {
                    pips
                },
                ..by(flag::FLASHBACK | flag::GIVEN)
            })
        }
        Casting::Flashback(_) => Err("engine:granted flashback cost".into()),
        Casting::Retrace => Ok(by(flag::RETRACE)),
        Casting::JumpStart => Ok(by(flag::JUMP_START)),
        Casting::OwnFrom(gx_ir::filter::Zone::Graveyard, more) if more.parts.is_empty() => {
            Ok(gx_prog::casting::Casting {
                yard_own: true,
                ..Default::default()
            })
        }
        Casting::Escape(c) => own_escape(c),
        Casting::Harmonize(c) if own_mana(&c.parts) => Ok(gx_prog::casting::Casting {
            subtype: gx_prog::casting::Casting::HARMONIZE,
            ..by(flag::FLASHBACK | flag::PRINTED)
        }),
        Casting::Mayhem(c) if own_mana(&c.parts) => Ok(gx_prog::casting::Casting {
            subtype: gx_prog::casting::Casting::MAYHEM,
            ..by(flag::YARD_COST | flag::PRINTED)
        }),
        Casting::Harmonize(_) => Err("engine:granted harmonize cost".into()),
        Casting::Mayhem(_) => Err("engine:granted mayhem cost".into()),
        _ => return None,
    })
}

/// Whether `parts` is the card's own mana cost alone.
fn own_mana(parts: &[CostPart]) -> bool {
    matches!(parts, [CostPart::ManaCostOf(ObjRef::Source)])
}

/// Escape for the card's own mana cost and other cards of the graveyard, any of them (CR 702.138a).
fn own_escape(c: &gx_ir::cost::Cost) -> Result<gx_prog::casting::Casting, Refusal> {
    use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Zone};
    let bad = || "engine:granted escape cost".to_owned();
    let [mana, CostPart::Move { set, count, to }] = c.parts.as_slice() else {
        return Err(bad());
    };
    let ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(all),
    } = set
    else {
        return Err(bad());
    };
    let n = u16::from(*count);
    // A card, and not the one that is cast: nothing more is asked of it.
    let any = all.iter().all(|f| match f {
        Filter::Card => true,
        Filter::Not(o) => matches!(**o, Filter::SameObject(ObjRef::Source)),
        _ => false,
    });
    if !own_mana(core::slice::from_ref(mana))
        || !any
        || *to != gx_ir::effect::Destination::Exile
        || !(1..=gx_prog::casting::GIVEN_ESCAPE_MOST).contains(&n)
    {
        return Err(bad());
    }
    Ok(gx_prog::casting::Casting {
        flags: gx_prog::casting::flag::ESCAPE | gx_prog::casting::flag::PRINTED,
        alt: gx_prog::spell::Leg {
            kind: gx_prog::spell_legs::EXILE_FROM_GRAVEYARD,
            n,
            filter: gx_prog::filter::Filter::ANY,
        },
        ..Default::default()
    })
}

/// Grants `casting`: a static ability that is only a way to cast its card.
fn grant_way(
    casting: gx_prog::casting::Casting,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    let row = crate::statics::StaticRow {
        casting: Some(casting),
        ..Default::default()
    };
    Ok(vec![Op::GrantStatic(push_static(row, list)?)])
}

/// A granted keyword ability with a row of its own: annihilator, myriad,
/// encore, unearth, a way to cast the card ([`way`]) and equip; `None` for any other.
fn grant_keyword(
    a: &Ability,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Option<Result<Vec<Op>, Refusal>> {
    use gx_ir::keyword::Keyword;
    match a {
        Ability::Keyword(Keyword::Annihilator(n)) => Some(grant_annihilator(*n, list)),
        Ability::Keyword(Keyword::Myriad) => Some(grant_myriad(list)),
        Ability::Keyword(Keyword::Dethrone) => {
            Some(crate::mech::dethrone::trigger(st).and_then(|tr| grant_keyword_trigger(tr, list)))
        }
        Ability::Keyword(Keyword::EncoreCost(c)) => Some(
            crate::mech::encore::granted(c)
                .and_then(|row| Ok((row, crate::mech::encore::table(st)?)))
                .and_then(|x| grant_yard(x, list)),
        ),
        Ability::Keyword(Keyword::Unearth(m)) => {
            Some(crate::cycling::unearth::granted(m, st).and_then(|x| grant_yard(x, list)))
        }
        Ability::Keyword(Keyword::Equip(m)) => {
            let cost = gx_ir::cost::Cost {
                parts: vec![gx_ir::cost::CostPart::Mana(*m)],
            };
            Some(grant_equip(&cost, None, false, st, list))
        }
        Ability::Keyword(Keyword::EquipWhere {
            cost,
            target,
            once_each_turn,
        }) => Some(grant_equip(cost, Some(target), *once_each_turn, st, list)),
        Ability::Keyword(Keyword::Word(_)) => {
            let row = crate::statics::StaticRow {
                words: crate::filter::family::words(core::slice::from_ref(a)),
                ..Default::default()
            };
            Some(push_static(row, list).map(|k| vec![Op::GrantStatic(k)]))
        }
        Ability::Keyword(Keyword::Miracle(m)) => {
            Some(crate::cycling::madness::given_miracle(m).and_then(|c| grant_way(c, list)))
        }
        Ability::Scoped(x) => Some(crate::cycling::given(x, st).and_then(|x| grant_row(x, list))),
        Ability::Casting(c) => way(c).map(|c| grant_way(c?, list)),
        _ => None,
    }
}

/// A granted static that is only rules about its grantee ("this creature can't
/// be blocked", CR 113.10, 509.1b): one rules part for each rule. A rule bit of
/// the flags byte is marked [`crate::rule::GRANTED`], so the layer walk puts it
/// in layer 6, where a later "loses all abilities" removes it (CR 613.1f,
/// 613.7); any other rule is the plain rules part.
fn granted_rules(s: &gx_ir::statics::StaticAbility) -> Result<Vec<Op>, Refusal> {
    if s.cond.is_some() || s.scope != gx_ir::statics::Scope::This || s.changes.is_empty() {
        return Err("engine:granted ability kind".into());
    }
    s.changes
        .iter()
        .map(|c| match c {
            gx_ir::change::Change::Rule(x) => match crate::rule::op(x) {
                Some(Op::Rule(b)) if b & !crate::rule::FLAG_BITS == 0 => {
                    Ok(Op::Rule(b | crate::rule::GRANTED))
                }
                Some(op) => Ok(op),
                None => Err("engine:granted ability kind".into()),
            },
            _ => Err("engine:granted ability kind".into()),
        })
        .collect()
}

pub(crate) fn grant_all(
    a: &Ability,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    if let Some(r) = grant_keyword(a, st, list) {
        return r;
    }
    if let Ability::Static(s) = a {
        return grant_static(s, st, list);
    }
    if let Ability::Replacement(r) = a {
        return grant_replacement(r, st, list);
    }
    if let Ability::CostMod(m) = a {
        let row = crate::statics::StaticRow {
            cost_mods: crate::costred::of_grantee(m, st)?,
            ..Default::default()
        };
        return Ok(vec![Op::GrantStatic(push_static(row, list)?)]);
    }
    let rows = match a {
        Ability::Activated { cost, limits, body } => {
            super::parts::act_mode::not_granted(limits)?;
            match super::several(cost, limits, body, st)? {
                Some(split) => {
                    let base = list
                        .iter()
                        .filter(|g| matches!(g.row, Kind::Activated(_)))
                        .count();
                    let shared_once = 0x8100u16 | (base as u16 & 0x00FF);
                    split
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (c, b, id))| {
                            let mut r = ability_row(&c, limits, &b, st, id)?;
                            r.mana_with_prev = r.mana && idx > 0;
                            super::split::share(&mut r, shared_once)?;
                            Ok((Kind::Activated(Box::new(r)), b))
                        })
                        .collect::<Result<Vec<_>, Refusal>>()?
                }
                None => vec![(
                    Kind::Activated(Box::new(ability_row(cost, limits, body, st, 0)?)),
                    body.clone(),
                )],
            }
        }
        Ability::Triggered { event, body } => {
            paid::none(body)?;
            let mut tr = trigger_row(event, body, st)?;
            // CR 603.2h: the next given event of one printed ability, with the
            // same effect, has the limit of the one before it.
            tr.once_with_prev = tr.this & gx_prog::spell::this::ONCE_EACH_TURN != 0
                && matches!(list.last(), Some(Granted { row: Kind::Trigger(p), .. })
                    if p.this & gx_prog::spell::this::ONCE_EACH_TURN != 0
                        && (p.ops.as_slice(), &p.words, &p.targets, p.cond)
                            == (tr.ops.as_slice(), &tr.words, &tr.targets, tr.cond));
            vec![(Kind::Trigger(Box::new(tr)), body.clone())]
        }
        _ => return Err("engine:granted ability kind".into()),
    };
    rows.iter().try_for_each(|(row, _)| giver_kept(row))?;
    let mut ops = Vec::with_capacity(rows.len());
    let several = rows.len() > 1;
    for (row, body) in rows {
        let shared = several || matches!(&row, Kind::Trigger(t) if t.once_with_prev);
        ops.push(push(row, &body, shared, st, list)?);
    }
    Ok(ops)
}

/// Appends `row`, whose body is `body`, and returns the op that names it. What the body itself
/// gives or delays (CR 113.10, 603.7a, 603.12) comes onto the same list first, so an ability
/// inside a given ability is one more row of the card. A row that shares its use with its
/// neighbour (`shared`) must stand next to it, so its body may add none.
fn push(
    row: Kind,
    body: &Body,
    shared: bool,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Op, Refusal> {
    let was = list.len();
    let effects = crate::effects::table_with(body, st, list)?;
    if shared && list.len() != was {
        return Err("engine:granted trigger nested".into());
    }
    let tokens = crate::tokens::body(body, st)?;
    let same = |g: &&Granted| core::mem::discriminant(&g.row) == core::mem::discriminant(&row);
    let k =
        u8::try_from(list.iter().filter(same).count()).map_err(|_| "engine:granted triggers")?;
    let op = match row {
        Kind::Activated(_) => Op::GrantActivated(k),
        Kind::Trigger(_) => Op::GrantTrigger(k),
        Kind::Static(_) => Op::GrantStatic(k),
    };
    list.push(Granted {
        row,
        effects,
        tokens,
    });
    Ok(op)
}

/// Refuses a row from `was` on that names its giver (CR 113.10, 201.5a), where the giver is not
/// the object of the static ability that gives the row: an effect, a body, or a given static.
pub(crate) fn no_giver(list: &[Granted], was: usize) -> Result<(), Refusal> {
    let names = |g: &Granted| match &g.row {
        Kind::Activated(a) => names_giver(a),
        Kind::Trigger(t) => gx_prog::spell::names_giver(&t.ops),
        Kind::Static(_) => false,
    };
    if list.iter().skip(was).any(names) {
        return Err("engine:granting object of an effect".into());
    }
    Ok(())
}

/// Whether the given ability `row` can keep the object that gave it, if its text names that object.
fn giver_kept(row: &Kind) -> Result<(), Refusal> {
    match row {
        Kind::Activated(r) => giver_fits(r),
        Kind::Trigger(t) if gx_prog::spell::names_giver(&t.ops) => trigger_fits(t),
        _ => Ok(()),
    }
}

/// Whether the text or the cost of the activated ability `r` names the object that gave it.
fn names_giver(r: &AbilityRow) -> bool {
    gx_prog::spell::names_giver(&r.ops) || gx_prog::spell::takes_giver(&r.legs)
}

/// An activated ability keeps its giver in the first word of its choice run, so nothing else of
/// it may write one there, and it holds one departed object besides its source.
fn giver_fits(r: &AbilityRow) -> Result<(), Refusal> {
    if !names_giver(r) {
        return Ok(());
    }
    let host = r.ops.iter().any(|w| {
        gx_prog::op::Instr::decode(*w).is_ok_and(|i| {
            i.op == gx_prog::op::Opcode::Get
                && i.args[2] == gx_prog::op::Arg::Imm(gx_prog::filter::prop::ATTACHED.into())
        })
    });
    if r.mana
        || r.zone != 0
        || r.modes != 0
        || r.divide != 0
        || host
        || r.legs.iter().any(super::parts::records_x)
    {
        return Err("engine:granting object beside another named object".into());
    }
    Ok(())
}

/// A given trigger that names its giver keeps it behind its event's group while it waits (CR 603.3):
/// not beside a group of its own, a use limit's mark, or an event that looks back, when the grant is
/// gone already (CR 603.10a).
fn trigger_fits(t: &TriggerRow) -> Result<(), Refusal> {
    let once = t.this & gx_prog::spell::this::ONCE_EACH_TURN != 0;
    if t.batch || once || t.on.looks_back() || t.on == gx_prog::spell::On::State {
        return Err("engine:granting object of a trigger".into());
    }
    Ok(())
}

/// Whether the `k`th static row of `list` only changes what its grantee's abilities cost: it has no part in a layer.
pub(crate) fn only_costs(list: &[Granted], k: u8) -> bool {
    let mut rows = list.iter().filter_map(|g| match &g.row {
        Kind::Static(s) => Some(s),
        _ => None,
    });
    let row = rows.nth(usize::from(k));
    row.is_some_and(|s| s.parts.is_empty() && !s.cost_mods.is_empty())
}

/// The filter on the event's object of the `k`th trigger row of `list`.
pub(crate) fn trigger_filter(list: &[Granted], k: u8) -> Option<gx_prog::filter::Filter> {
    let mut rows = list.iter().filter_map(|g| match &g.row {
        Kind::Trigger(t) => Some(t.filter),
        _ => None,
    });
    rows.nth(usize::from(k))
}

/// Gives the `k`th trigger row of `list` the condition that the turn is the one its record waits for
/// (`cond::ITS_TURN`; CR 603.7a). A row has one condition.
pub(crate) fn in_its_turn(
    list: &mut [Granted],
    k: u8,
    waits: gx_ir::ability::Waits,
) -> Result<(), Refusal> {
    use gx_prog::spell::cond;
    let mut rows = list.iter_mut().filter_map(|g| match &mut g.row {
        Kind::Trigger(t) => Some(t),
        _ => None,
    });
    let row = rows.nth(usize::from(k)).ok_or("engine:granted triggers")?;
    if row.cond.kind != cond::NONE || row.members.iter().any(|c| c.kind != cond::NONE) {
        return Err("engine:delayed trigger turn and condition".into());
    }
    row.cond = gx_prog::spell::Cond {
        kind: cond::ITS_TURN,
        value: match waits {
            gx_ir::ability::Waits::ExtraTurn => cond::EXTRA_TURN,
            gx_ir::ability::Waits::YourNextTurn => cond::NEXT_TURN,
            gx_ir::ability::Waits::NextTurn => cond::NEXT_TURN_OF_ANY,
            gx_ir::ability::Waits::TheirStep => cond::TURN_OF_KEPT,
            gx_ir::ability::Waits::TheirNextTurn => cond::NEXT_TURN_OF_KEPT,
            gx_ir::ability::Waits::Haunt => 0,
        },
        ..gx_prog::spell::Cond::NONE
    };
    Ok(())
}

/// [`grant_all`] of an ability that is one row: its one op.
pub(crate) fn grant(a: &Ability, st: &Subtypes, list: &mut Vec<Granted>) -> Result<Op, Refusal> {
    let was = list.len();
    let ops = grant_all(a, st, list)?;
    no_giver(list, was)?;
    match ops.as_slice() {
        [op] => Ok(*op),
        _ => Err("engine:granted mana choice".into()),
    }
}

/// [`grant`] of a triggered ability: its index among the list's triggers.
pub(crate) fn compile(a: &Ability, st: &Subtypes, list: &mut Vec<Granted>) -> Result<u8, Refusal> {
    match a {
        Ability::Triggered { .. } => match grant(a, st, list)? {
            Op::GrantTrigger(k) => Ok(k),
            _ => Err("engine:granted ability kind".into()),
        },
        _ => Err("engine:granted ability kind".into()),
    }
}

/// [`compile`] for a delayed trigger holding an object set (`DelayedTrigger.hold`).
pub(crate) fn compile_held(
    a: &Ability,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<u8, Refusal> {
    let Ability::Triggered { event, body } = a else {
        return Err("engine:granted ability kind".into());
    };
    paid::none(body)?;
    let row = Kind::Trigger(Box::new(trigger_row_with(event, body, st, (true, None))?));
    let was = list.len();
    let op = push(row, body, false, st, list)?;
    no_giver(list, was)?;
    match op {
        Op::GrantTrigger(k) => Ok(k),
        _ => Err("engine:granted ability kind".into()),
    }
}

/// Compiles onto `list` the row that returns an exiled object right after `event` (CR 610.3): no
/// ability, but an event to hear and the op that the engine runs (`routine::until`): the object in
/// `ctx.event_a` comes back under its owner's control (CR 610.3c).
pub(crate) fn returning(
    event: &gx_ir::ability::TriggerEvent,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    let owner = crate::routine::m1p::delayed::PUT_OWNER;
    let back = format!("PUT_ONTO_BATTLEFIELD ctx.event_a, ctx.controller, #{owner}");
    let mut row = trigger_row(event, &Body::default(), st)?;
    (row.ops, row.regs) = (crate::routine::assemble_text(&back)?, 1);
    // Test-only wrong compile (CR 610.3): whichever player the event is of, it ends the exile.
    if crate::toggle::on("until-monarch-any-seat") {
        row.seat = gx_prog::spell::seat::ANY;
    }
    grant_keyword_trigger(row, list)
}

/// Whether an effect table holds no part.
fn bare(t: &Table) -> bool {
    t.iter().all(Vec::is_empty)
}

/// Whether `legs` ask nothing but that the holder be sacrificed.
fn only_sacrificed(legs: &[gx_prog::spell::Leg]) -> bool {
    let own = gx_prog::spell::leg::SACRIFICE_SELF;
    legs.iter().all(|l| l.kind == own)
}

/// Whether a granted activated row is the printed row `own`, field for field,
/// and keeps nothing between uses: a mana ability with no cost but its tap
/// symbol, no leg, no target, no identity, no zone, no shield, copy template
/// or watch. Two given
/// rows may also both sacrifice their holder (`given`). Such a row is the same ability whoever has it
/// (CR 113.10a, 605.1a), so a grant names the printed row. A row with "once each turn" or any other
/// leg is never shared: its mark is kept by routine id (CR 602.5b, 113.2c).
/// Every field is destructured, so a new field cannot be forgotten.
fn same_row(own: &AbilityRow, g: &AbilityRow, given: bool) -> bool {
    let AbilityRow {
        cost,
        tap,
        mana,
        ops,
        adds,
        words,
        targets,
        regs,
        sorcery,
        legs,
        identity,
        zone,
        up_to,
        modes,
        mode_targets,
        mode_history: _, // only an ability with modes has one
        counts,
        run_word,
        picks,
        totals,
        count_read,
        divide,
        any_player,
        zero_mana,
        sort,
        mana_with_prev,
        tally,
        created,
        created_filters: _, // only `created` names them
        created_bodies: _,  // the same
        permits,
        copy_excepts,
        copy_names,
        watches,
    } = g;
    let clean = *mana
        && *tap
        && targets.is_empty()
        && (legs.is_empty() || given && only_sacrificed(legs))
        && *identity == 0
        && *zone == 0
        && *up_to == 0
        && *modes == 0
        && mode_targets.is_empty()
        && *counts == 0
        && *run_word == 0
        && picks.is_none()
        && totals.is_empty()
        && count_read.is_none()
        && *divide == 0
        && created.is_empty()
        && permits.is_empty()
        && copy_excepts.is_empty()
        && copy_names.is_empty()
        && watches.is_empty();
    clean
        && own.cost == *cost
        && own.tap == *tap
        && own.mana == *mana
        && own.ops == *ops
        && own.adds == *adds
        && own.words == *words
        && own.targets.is_empty()
        && own.regs == *regs
        && own.sorcery == *sorcery
        && own.legs == *legs
        && own.identity == *identity
        && own.zone == *zone
        && (own.up_to, own.modes) == (*up_to, 0)
        && own.mode_targets.is_empty()
        && own.counts == *counts
        && own.count_read.is_none()
        && own.divide == 0
        && (own.any_player, own.zero_mana, own.sort) == (*any_player, *zero_mana, *sort)
        && own.mana_with_prev == *mana_with_prev
        && own.tally == *tally
        && own.created.is_empty()
        && (own.copy_excepts.len(), own.copy_names.len()) == (0, 0)
        && own.watches.is_empty()
}

/// The row among `kept` that is the given activated row `g`, given before by another ability of the card.
fn twin(kept: &[Granted], g: &Granted) -> Option<usize> {
    let plain = |x: &Granted| bare(&x.effects) && x.tokens.is_empty();
    let Kind::Activated(a) = &g.row else {
        return None;
    };
    kept.iter().position(|k| {
        plain(k) && plain(g) && matches!(&k.row, Kind::Activated(b) if same_row(b, a, true))
    })
}

/// Splits the granted activated rows into those a printed row stands for and
/// those to append: the index each takes in the face's ability list (a printed
/// row's, or after the printed ones), by granted index, and the rows to append.
fn share(row: &Row, acts: Vec<Granted>) -> (Vec<u8>, Vec<Granted>) {
    let own_ab = row.abilities.len();
    let mut map: Vec<u8> = Vec::with_capacity(acts.len());
    let mut kept = Vec::with_capacity(acts.len());
    for g in acts {
        if let Some(i) = twin(&kept, &g) {
            // Wrong compile: every such grant names the first row given.
            let i = if crate::toggle::on("granted-row-shared-names-first") {
                0
            } else {
                i
            };
            map.push((own_ab + i) as u8);
            continue;
        }
        let shared = match &g.row {
            Kind::Activated(a) if bare(&g.effects) && g.tokens.is_empty() => {
                (0..own_ab).find(|&i| {
                    row.effects.abilities.get(i).is_none_or(bare)
                        && row.tokens.abilities.get(i).is_none_or(Vec::is_empty)
                        && same_row(&row.abilities[i], a, false)
                })
            }
            _ => None,
        };
        match shared {
            // Wrong engine: every shared grant names the first row.
            Some(i) => map.push(if crate::toggle::on("granted-row-shared-names-first") {
                0
            } else {
                i as u8
            }),
            None => {
                map.push((own_ab + kept.len()) as u8);
                kept.push(g);
            }
        }
    }
    (map, kept)
}

/// Whether `op` applies in layer 6 or later (`walk_made.rs` requires `>= L6`).
const fn allowed_granted_op(op: Op) -> bool {
    matches!(
        op,
        Op::ModPt { .. }
            | Op::AddKeywords(_)
            | Op::RemoveKeywords(_)
            | Op::RemoveAll
            | Op::Rule(_)
            | Op::SetPt { .. }
            | Op::SetPower(_)
            | Op::SetToughness(_)
            | Op::SetBasePtCount(_, _)
            | Op::ModPtCount(_)
            | Op::Double
            | Op::Switch
            | Op::GrantTrigger(_)
            | Op::GrantActivated(_)
            | Op::SetPtLinked(_)
    )
}

/// Compiles a granted static ability onto `list` (or inline rule ops for a
/// plain self-rule static) and returns its layer-6 ops.
fn grant_static(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    if s.cond.is_none()
        && s.scope == gx_ir::statics::Scope::This
        && !s.changes.is_empty()
        && !crate::player_rule::untap_others(s)
        && s.changes.iter().all(|c| matches!(c, Change::Rule(_)))
        && !s.changes.iter().any(
            |c| matches!(c, Change::Rule(x) if matches!(&**x, gx_ir::rule::Rule::MaxBlockers(_))),
        )
        && !s.changes.iter().any(
            |c| matches!(c, Change::Rule(x) if matches!(&**x, gx_ir::rule::Rule::CantHappen(_))),
        )
    {
        return granted_rules(s);
    }
    if let Some(row) = blocker_limit_row(s, st)? {
        return Ok(vec![Op::GrantStatic(push_static(row, list)?)]);
    }
    compile_static(s, st, list)
}

/// A granted static whose changes are rule bits and a blocker limit (CR 509.1b,
/// 613.1f): its marker parts live in layer 6 and are read by `gx-core` while the
/// grant stands in the chain. The limit is a marker, not a rule bit: no lane gets
/// a new bit (SLOTS).
fn blocker_limit_row(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
) -> Result<Option<crate::statics::StaticRow>, Refusal> {
    if s.cond.is_some()
        || s.scope != gx_ir::statics::Scope::This
        || s.changes.is_empty()
        || !s.changes.iter().all(|c| matches!(c, Change::Rule(_)))
        || !s.changes.iter().any(
            |c| matches!(c, Change::Rule(x) if matches!(&**x, gx_ir::rule::Rule::MaxBlockers(_))),
        )
    {
        return Ok(None);
    }
    let sc = crate::statics::scope(&gx_ir::statics::Scope::This, st, false)?;
    let mut parts = Vec::new();
    for c in &s.changes {
        let Change::Rule(x) = c else {
            return Ok(None);
        };
        match &**x {
            gx_ir::rule::Rule::MaxBlockers(n) if *n >= 1 => parts.push(crate::statics::PartRow {
                op: Op::Rule(crate::rule::GRANTED),
                ext: gx_prog::combat::GRANTED_MAX_BLOCKERS | u16::from(*n),
                scope: sc,
            }),
            _ => match crate::rule::op(x) {
                Some(Op::Rule(b)) if b & !crate::rule::FLAG_BITS == 0 => {
                    parts.push(crate::statics::PartRow {
                        op: Op::Rule(b | crate::rule::GRANTED),
                        ext: 0,
                        scope: sc,
                    });
                }
                _ => return Err("engine:granted ability kind".into()),
            },
        }
    }
    if parts.is_empty() || parts.len() > 8 {
        return Err("engine:granted ability kind".into());
    }
    Ok(Some(crate::statics::StaticRow {
        parts,
        ..Default::default()
    }))
}

/// The row of a granted static about objects: what can't happen to them as rows of the can't class
/// (CR 614.17b), the rest as a printed one has it.
fn object_row(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    combat: &mut Vec<gx_prog::combat::Check>,
    list: &mut Vec<Granted>,
) -> Result<crate::statics::StaticRow, Refusal> {
    let (mut filters, mut conds) = (Vec::new(), Vec::new());
    let mut row = crate::statics::StaticRow::default();
    let mut pf =
        crate::replace::ProgFilters::with_conds(st, &mut filters, &mut conds, &mut row.repl_bodies);
    let rest = crate::replace::cant::object_events(s, &mut pf, &mut row.repl)?;
    if !filters.is_empty() || !conds.is_empty() {
        return Err("engine:granted static condition".into());
    }
    let Some(rest) = rest else { return Ok(row) };
    let made = crate::statics::row_with(&rest, st, combat, list)?;
    Ok(crate::statics::StaticRow {
        repl: row.repl,
        repl_bodies: row.repl_bodies,
        ..made
    })
}

/// Compiles a granted static ability onto `list` and returns `Op::GrantStatic(k)`.
fn compile_static(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    use gx_prog::player_rule::kind as pr_kind;
    // CR 101.2, 104.2b, 104.3a: a player who can't lose or win has it from a row of the can't class.
    let mut end = crate::statics::StaticRow::default();
    if crate::replace::game_end(s, &mut end.repl)? {
        return Ok(vec![Op::GrantStatic(push_static(end, list)?)]);
    }
    let of_seat =
        matches!(s.scope, gx_ir::statics::Scope::Players(_)) || crate::player_rule::untap_others(s);
    let row = if of_seat {
        let mut pr = Vec::new();
        let ok = crate::player_rule::row(s, st, &mut pr)?
            && !pr.is_empty()
            && pr.iter().all(|r| {
                matches!(
                    r.kind,
                    pr_kind::HAND_SIZE
                        | pr_kind::EXTRA_LANDS
                        | pr_kind::PLAY_LANDS_FROM_GRAVE
                        | pr_kind::UNTAP_OTHERS
                        | pr_kind::SHOWN
                )
            });
        if !ok {
            return Err("engine:granted ability kind".into());
        }
        crate::statics::StaticRow {
            player_rules: pr,
            ..Default::default()
        }
    } else {
        let (mut combat, was) = (Vec::new(), list.len());
        let row = object_row(s, st, &mut combat, list)?;
        no_giver(list, was)?;
        if !combat.is_empty() {
            return Err("engine:granted static combat".into());
        }
        if (row.parts.is_empty() && row.repl.is_empty())
            || row.parts.len() > 8
            || row.ascend
            || row.yard
        {
            return Err("engine:granted ability kind".into());
        }
        if row.cond_tree.is_some() {
            return Err("engine:granted static condition".into());
        }
        for p in &row.parts {
            if matches!(p.op, Op::GrantStatic(_)) {
                return Err("engine:granted static nested".into());
            }
            if !allowed_granted_op(p.op) {
                return Err("engine:granted static early layer".into());
            }
        }
        row
    };
    Ok(vec![Op::GrantStatic(push_static(row, list)?)])
}

/// Grants the replacement effect `r` (CR 113.10, 614.1a): the rows a printed one has, of a given static. A
/// given one is read from the grantee, which knows no filter or condition row of the card that gives it, so
/// each names what it is about by a fixed code: the grantee, what that is attached to, or anything.
fn grant_replacement(
    r: &gx_ir::ability::Repl,
    st: &Subtypes,
    list: &mut Vec<Granted>,
) -> Result<Vec<Op>, Refusal> {
    use crate::replace::{ProgFilters, filter};
    let mut row = crate::statics::StaticRow::default();
    let (mut filters, mut conds) = (Vec::new(), Vec::new());
    let mut pf = ProgFilters::with_conds(st, &mut filters, &mut conds, &mut row.repl_bodies);
    crate::replace::row(r, &mut row.repl, &mut pf)?;
    let fixed = |d: &crate::replace::ReplDef| {
        [filter::SELF, filter::HOST].contains(&d.affected) && d.source == filter::ANY
            || d.source == filter::SELF && d.affected == filter::ANY
    };
    if row.repl.is_empty()
        || !filters.is_empty()
        || !conds.is_empty()
        || !row.repl.iter().all(fixed)
        || crate::replace::drawn::run(r).is_some()
    {
        return Err("engine:granted replacement".into());
    }
    Ok(vec![Op::GrantStatic(push_static(row, list)?)])
}

/// The part of an effect that says `h` can't happen to its object (CR 611.2, 614.17): the rows a given static has.
pub(crate) fn ban(h: Happening, st: &Subtypes, list: &mut Vec<Granted>) -> Result<Op, Refusal> {
    let s = gx_ir::statics::StaticAbility {
        scope: gx_ir::statics::Scope::This,
        changes: vec![Change::Rule(Box::new(Rule::CantHappen(h)))],
        cond: None,
    };
    let k = push_static(object_row(&s, st, &mut Vec::new(), list)?, list)?;
    // Wrong compile (scenario mutant `BanOfAnEffectIsAnAbility`, CR 613.11): the object has it as an ability.
    Ok(match crate::toggle::on("ban-of-an-effect-is-an-ability") {
        true => Op::GrantStatic(k),
        false => Op::BanStatic(k),
    })
}

/// Appends `row` to the statics the card gives; its place among them.
pub(crate) fn push_static(
    row: crate::statics::StaticRow,
    list: &mut Vec<Granted>,
) -> Result<u8, Refusal> {
    let k = list
        .iter()
        .filter(|x| matches!(x.row, Kind::Static(_)))
        .count();
    if k >= MAX_GRANTED_STATICS {
        return Err("engine:granted statics".into());
    }
    list.push(Granted {
        row: Kind::Static(Box::new(row)),
        effects: Table::new(),
        tokens: Vec::new(),
    });
    Ok(k as u8)
}

/// Appends the granted triggers, activated abilities and statics after the
/// face's own, and rebases every [`Op::GrantTrigger`], [`Op::GrantActivated`]
/// and [`Op::GrantStatic`] onto its list. Rows at an index of
/// `row.own_triggers` or more are granted, and so are the last
/// `row.granted_abilities` abilities and `row.granted_statics` statics. A card
/// with none changes nothing.
pub(super) fn finish(row: &mut Row, granted: Vec<Granted>) -> Result<(), Refusal> {
    let (own, own_ab, own_st) = (row.triggers.len(), row.abilities.len(), row.statics.len());
    row.own_triggers = own as u8;
    let (mut acts, mut trigs, mut stats) = (Vec::new(), Vec::new(), Vec::new());
    for g in granted {
        match g.row {
            Kind::Activated(_) => acts.push(g),
            Kind::Trigger(_) => trigs.push(g),
            Kind::Static(st) => stats.push(*st),
        }
    }
    let (map, acts) = share(row, acts);
    if !row.chapters.is_empty() {
        row.chapters.resize(own + trigs.len(), 0);
    }
    if trigs.is_empty() && acts.is_empty() && map.is_empty() && stats.is_empty() {
        return Ok(());
    }
    if own + trigs.len() > usize::from(MAX_TRIGGERS)
        || row.effects.triggers.len() > own
        || row.tokens.triggers.len() > own
    {
        return Err("engine:granted triggers".into());
    }
    // CR 602.1: the card's ability window holds its own and granted rows.
    if own_ab + acts.len() > super::MAX_ABILITIES
        || row.effects.abilities.len() > own_ab
        || row.tokens.abilities.len() > own_ab
    {
        return Err("engine:granted abilities".into());
    }
    if stats.len() > MAX_GRANTED_STATICS || own_st + stats.len() > usize::from(u8::MAX) {
        return Err("engine:granted statics".into());
    }
    if !trigs.is_empty() {
        row.effects.triggers.resize(own, Table::new());
        row.tokens.triggers.resize(own, Vec::new());
    }
    if !acts.is_empty() {
        row.effects.abilities.resize(own_ab, Table::new());
        row.tokens.abilities.resize(own_ab, Vec::new());
        row.granted_abilities = acts.len() as u8;
    }
    if !stats.is_empty() {
        row.granted_statics = stats.len() as u8;
        row.statics.extend(stats);
    }
    for g in trigs.into_iter().chain(acts) {
        match g.row {
            Kind::Trigger(t) => {
                row.triggers.push(*t);
                row.effects.triggers.push(g.effects);
                row.tokens.triggers.push(g.tokens);
            }
            Kind::Activated(a) => {
                row.abilities.push(*a);
                row.effects.abilities.push(g.effects);
                row.tokens.abilities.push(g.tokens);
            }
            Kind::Static(_) => {}
        }
    }
    let rebase = |op: &mut Op| match op {
        Op::GrantTrigger(k) => *k += own as u8,
        Op::GrantActivated(k) => *k = map[usize::from(*k)],
        Op::GrantStatic(k) | Op::BanStatic(k) | Op::SeatStatic(k, _) => *k += own_st as u8,
        _ => {}
    };
    each_op(row, rebase);
    texts_of_replacements(row, own as u16);
    made_in_place_of_draws(row)
}

/// Puts the row of its text, behind the face's `own` triggers, in each replacement that has one, and whether that
/// text spends the permanent it belongs to (CR 616.1).
fn texts_of_replacements(row: &mut Row, own: u16) {
    let steps = row.repl_bodies.iter_mut().flat_map(|b| &mut b.steps);
    for s in steps.filter(|s| s.act == gx_prog::repl::body::act::RUN) {
        s.what += own;
        let text = row.triggers.get(usize::from(s.what));
        if text.is_some_and(crate::replace::drawn::spends_its_own) {
            s.on = gx_prog::repl::body::on::SOURCE;
        }
    }
}

/// Puts the row of its routine in each replacement that an effect makes for a draw to come: until here it held the
/// place of the part that names the row in the effect table of the ability (`routine::made::printed`; CR 614.11).
fn made_in_place_of_draws(row: &mut Row) -> Result<(), Refusal> {
    let x = &row.effects;
    let spell = core::iter::once((&mut row.created_bodies, Some(&x.spell)));
    let abilities = (row.abilities.iter_mut().enumerate())
        .map(|(i, a)| (&mut a.created_bodies, x.abilities.get(i)));
    let triggers = (row.triggers.iter_mut().enumerate())
        .map(|(i, t)| (&mut t.created_bodies, x.triggers.get(i)));
    for (bodies, table) in spell.chain(abilities).chain(triggers) {
        let steps = bodies.iter_mut().flat_map(|b| &mut b.steps);
        for s in steps.filter(|s| s.act == gx_prog::repl::body::act::RUN) {
            let part = table.and_then(|t| t.get(usize::from(s.what))?.first());
            let Some(Op::GrantTrigger(k)) = part.map(|p| p.op) else {
                return Err("compile:routine in place of a draw".into());
            };
            s.what = u16::from(k);
        }
    }
    Ok(())
}

/// Calls `f` on every op of the row's statics and effects.
fn each_op(row: &mut Row, f: impl Fn(&mut Op)) {
    let statics = row.statics.iter_mut().flat_map(|s| s.parts.iter_mut());
    statics.for_each(|p| f(&mut p.op));
    row.enter.copy_given.iter_mut().for_each(&f);
    row.enter.copy_then.iter_mut().for_each(&f);
    let x = &mut row.effects;
    let tables = x.triggers.iter_mut().chain(&mut x.abilities);
    let all = tables.chain(core::iter::once(&mut x.spell));
    all.flatten().flatten().for_each(|p| f(&mut p.op));
}

/// Adds the face's own activated ability `a` to a row that [`finish`] has done: after its own ones
/// and before those it gives, which stay the last (CR 602.1, 113.10a), each grant naming its row.
pub(crate) fn add_own(row: &mut Row, a: super::AbilityRow) {
    let at = row.abilities.len() - usize::from(row.granted_abilities);
    row.abilities.insert(at, a);
    let (tokens, effects) = (&mut row.tokens.abilities, &mut row.effects.abilities);
    tokens.insert(at.min(tokens.len()), Vec::new());
    effects.insert(at.min(effects.len()), Table::new());
    each_op(row, |op| {
        if let Op::GrantActivated(k) = op
            && usize::from(*k) >= at
        {
            *k += 1;
        }
    });
}
