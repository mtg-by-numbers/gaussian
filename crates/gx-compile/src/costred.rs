//! `gx-compile::costred`: static abilities that change what spells cost
//! (CR 601.2f, 118.7) as the face's cost modifier rows
//! (`gx_prog::costmod::CostMod`).
//!
//! One [`gx_ir::costred::CostMod`] becomes one row: whose spells (`YOU`,
//! `OPPONENTS` or both, `flag`), the pips moved, and the spell filter
//! compiled like any other (`crate::filter::compile`, subtypes numbered
//! with the program's). A face has at most [`MAX_PER_FACE`] rows, else
//! `engine:cost modifiers`; a filter on the spell itself ("this spell") is
//! refused `engine:cost modifier of the spell itself`: a row is read from
//! the battlefield. A change of what activated abilities cost is [`abilities`]'.

mod abilities;

use crate::filter::{Refusal, Site, Subtypes};
use crate::routine::counter;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::costred::{CostMod, Priced, Scale, Who};
use gx_ir::effect::Mana;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Prop, Zone};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::Value;
use gx_prog::costmod::{self, flag};
use gx_prog::filter::atom;
use gx_prog::spell::{GENERIC, Pips};
use gx_prog::subtype_kinds::ty;

pub use costmod::MAX_PER_FACE;

/// A face's cost modifier rows, in printed order.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    /// The rows (at most [`MAX_PER_FACE`]).
    pub mods: Vec<costmod::CostMod>,
    /// The watches the rows' [`costmod::CostMod::tally`] name by their place here.
    pub watches: Vec<gx_prog::spell::tally::Watch>,
}

/// The [`Pips`] index of a coloured type: W U B R G C.
const fn lane(m: Mana) -> usize {
    match m {
        Mana::W => 0,
        Mana::U => 1,
        Mana::B => 2,
        Mana::R => 3,
        Mana::G => 4,
        Mana::C => 5,
        // Never a cost symbol: past the lanes, so a cost naming it is refused.
        Mana::Chosen | Mana::Any => 8,
    }
}

/// Compiles the cost modifier `m` of a face into `row`: one that holds under a condition ("during
/// your turn ...", CR 611.3a) names its place in `repl_conds` ([`gx_prog::player_rule::gate`]).
/// Every other place an ability can stand has [`row`], which refuses the condition by name.
pub(crate) fn of_face(
    m: &CostMod,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    let Some(c) = &m.cond else {
        return row(m, st, &mut face.cost_mods);
    };
    let free = CostMod {
        cond: None,
        ..m.clone()
    };
    row(&free, st, &mut face.cost_mods)?;
    // Whom its source attacks is no fact of a cost; what is granted, or known by the targets of
    // the spell, is read elsewhere too.
    let plain = |r: &costmod::CostMod| r.grant == 0 && r.flags & flag::TARGETING == 0;
    let made = face.cost_mods.mods.last_mut().filter(|r| plain(r));
    // The card that is cast leaves the hand first (CR 601.2a), which the listing does not see.
    let apart = crate::combat::gated::of_defender(c) || matches!(c, StaticCond::OpponentHasMore(_));
    let (Some(made), false) = (made, apart) else {
        return Err(CONDITION.to_owned());
    };
    made.when = gx_prog::player_rule::gate::with(0, face.repl_conds.len())
        .ok_or("engine:conditional replacement rows")?;
    let cond = crate::combat::gated::condition(c, st)?;
    face.repl_conds.push((cond, crate::replace::filter::YOU));
    Ok(())
}

/// The refusal of a cost modifier under a condition where none is read.
const CONDITION: &str = "engine:cost modifier condition";

/// Compiles the cost modifier `m` into `rows`.
pub fn row(m: &CostMod, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    row_with(m, st, rows, false)
}

/// The cost change over spells that target "this" which the static `s` gives each permanent of
/// a battlefield set (CR 613.1f, 113.10), and the filter of that set; `None` for any other static.
pub fn granted(s: &StaticAbility) -> Option<(&CostMod, Filter)> {
    let (
        Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }),
        None,
    ) = (&s.scope, &s.cond)
    else {
        return None;
    };
    let [Change::GrantAbility(a)] = s.changes.as_slice() else {
        return None;
    };
    let Ability::CostMod(m) = &**a else {
        return None;
    };
    let this = matches!(&m.spells, Filter::HasTargetMatching(of) if **of == Filter::SameObject(ObjRef::Source));
    let all = || Filter::AllOf(vec![Filter::Zone(Zone::Battlefield), filter.clone()]);
    this.then(|| (&**m, all()))
}

/// The row of a given change of what abilities of its grantee cost ("this Equipment's equip abilities", CR 113.10,
/// 601.2f): `gx-core` reads it from the object whose ability is activated, so any other given one is refused.
pub(crate) fn of_grantee(m: &CostMod, st: &Subtypes) -> Result<Vec<costmod::CostMod>, Refusal> {
    let own = m.spells == Filter::SameObject(ObjRef::Source) && m.scale.bare().0 == &Scale::Fixed;
    if !own || m.cond.is_some() || !matches!(m.of, Priced::Abilities { .. }) {
        return Err("engine:granted ability kind".into());
    }
    let mut rows = Rows::default();
    row(m, st, &mut rows)?;
    Ok(rows.mods)
}

/// The row of a [`granted`] cost change: on the granting permanent, over the grantees. Each has
/// the ability itself, so it is not [`flag::ONCE_PER_SPELL`] (CR 113.10, 601.2f).
pub fn granted_row(
    (m, grantees): (&CostMod, Filter),
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let m = CostMod {
        spells: Filter::HasTargetMatching(Box::new(grantees)),
        ..m.clone()
    };
    row_with(&m, st, rows, false)?;
    if let Some(r) = rows.mods.last_mut() {
        r.flags &= !flag::ONCE_PER_SPELL;
    }
    Ok(())
}

/// [`row`] for a modifier its source works from the command zone as well as
/// the battlefield (CR 113.6b, 903.6): the row is flagged [`flag::COMMAND`],
/// and a leading "other than this" on the spell is the row's [`flag::OTHER`]
/// (the source is never a spell it changes).
pub fn row_in_command(m: &CostMod, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    row_with(m, st, rows, true)
}

/// [`row`] for a modifier that a spell works while it is on the stack, and nowhere else (CR 113.6b, 601.2f). Nothing in
/// the row says so: an instant or sorcery is a source nowhere else (CR 113.6), and another card with such a static is
/// refused. Only an increase for spells that target it: the walk looks no further.
pub fn row_on_stack(
    m: &CostMod,
    st: &Subtypes,
    types: u16,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let this = Filter::SameObject(ObjRef::Source);
    let own = matches!(&m.spells, Filter::HasTargetMatching(t) if **t == this);
    let spell = types & (ty::INSTANT | ty::SORCERY) != 0;
    if !spell || !own || !m.increase || m.scale != Scale::Fixed || m.cond.is_some() {
        return Err("engine:scoped cost".into());
    }
    row_with(m, st, rows, false)
}

/// `f` without its conjuncts that exclude the source ("other"), and whether it had one.
fn without_self(f: &Filter) -> (Filter, bool) {
    let Filter::AllOf(parts) = f else {
        return (f.clone(), false);
    };
    let other =
        |p: &Filter| matches!(p, Filter::Not(x) if **x == Filter::SameObject(ObjRef::Source));
    if !parts.iter().any(other) {
        return (f.clone(), false);
    }
    let rest: Vec<Filter> = parts.iter().filter(|p| !other(p)).cloned().collect();
    let kept = match <[Filter; 1]>::try_from(rest) {
        Ok([one]) => one,
        Err(rest) => Filter::AllOf(rest),
    };
    (kept, true)
}

/// The bits of whose spells or abilities a row changes.
const fn who_of(who: Who) -> u16 {
    match who {
        Who::You => flag::YOU,
        Who::Opponents => flag::OPPONENTS,
        Who::All => flag::YOU | flag::OPPONENTS,
    }
}

fn pips_of(m: &CostMod) -> Result<Pips, Refusal> {
    let mut pips: Pips = [0; 8];
    for &(colour, n) in &m.pips {
        let at = colour.map_or(GENERIC, lane);
        let p = pips
            .get_mut(at)
            .ok_or_else(|| "engine:cost modifiers".to_owned())?;
        *p = p.saturating_add(n);
    }
    Ok(pips)
}

/// The flag bits of a row besides who it changes.
fn flags_of(m: &CostMod, command: bool, other: bool) -> u16 {
    let bit = |on: bool, f: u16| if on { f } else { 0 };
    bit(m.increase, flag::INCREASE)
        | bit(m.coloured_only, flag::COLOURED_ONLY)
        | bit(m.scale == Scale::PerCommanderCast, flag::PER_CMDR_CAST)
        | bit(
            matches!(m.scale, Scale::PerPlayerCounter(_)),
            flag::PER_SEAT_COUNTER,
        )
        | bit(matches!(m.scale, Scale::PerCounted(_)), flag::PER_FILTER)
        | bit(command, flag::COMMAND)
        | bit(other, flag::OTHER)
}

/// The filter a [`Scale::PerCounted`] row counts (CR 601.2f, 118.7a): the caster's own
/// battlefield walk, so only a reduction of your own spells names it; any other scale
/// counts no filter ([`Filter::ANY`](gx_prog::filter::Filter::ANY)).
fn counted_of(m: &CostMod, st: &Subtypes) -> Result<gx_prog::filter::Filter, Refusal> {
    use crate::routine::m1p::costred::{COUNT, filtered};
    match &m.scale {
        Scale::PerCounted(set) if !m.increase && m.who == Who::You => filtered(set, st, true)
            .map_err(|e| {
                if e == COUNT {
                    "engine:count reduction".to_owned()
                } else {
                    e
                }
            }),
        Scale::PerCounted(_) => Err("engine:cost modifier count increase".into()),
        _ => Ok(gx_prog::filter::Filter::ANY),
    }
}

/// `m` without the floor of its scale, refused for a spell (CR 601.2f): a floor is only of an
/// ability's cost.
fn bare_spell(m: &CostMod) -> Result<CostMod, Refusal> {
    let (bare, floor) = m.scale.bare();
    if floor != 0 {
        return Err("engine:cost modifier floor".into());
    }
    Ok(CostMod {
        scale: bare.clone(),
        ..m.clone()
    })
}

/// The flag and the tally of a [`Scale::Number`]: the power of the source or a tally of this turn (CR
/// 601.2f, 208.1, 500.4). None for any other scale.
pub(super) fn number_of(m: &CostMod) -> Result<(u16, u16), Refusal> {
    let Scale::Number(v) = m.scale.bare().0 else {
        return Ok((0, 0));
    };
    let read = match v {
        Value::Expr(e) => match &**e {
            Expr::Of(Prop::Power, ObjRef::Source) => Some((flag::PER_NUMBER, 0)),
            // CR 208.1, 702.179f: the power of the host, or the seat's speed; the fixed
            // ids are the property codes (`gx_prog::filter::prop`).
            Expr::Of(Prop::Power, ObjRef::AttachedToSource) => {
                Some((flag::PER_NUMBER, u16::from(gx_prog::filter::prop::POWER)))
            }
            Expr::Speed(gx_ir::filter::PlayerRef::You) => {
                Some((flag::PER_NUMBER, u16::from(gx_prog::filter::prop::SPEED)))
            }
            Expr::TurnHistory(p, h) => {
                crate::enter::spell_fact::tally(p, *h).map(|id| (flag::PER_TALLY, id))
            }
            _ => None,
        },
        _ => None,
    };
    read.ok_or_else(|| "engine:cost modifier number".into())
}

/// The row of a modifier that an effect gives a player: a [`Scale::Number`] is what the record of the
/// effect keeps ([`flag::PER_NUMBER`]; CR 608.2h).
/// `next`: it is used up by the next spell it covers ([`flag::NEXT_SPELL`]; CR 601.2i, 611.2a).
pub(crate) fn seat_row(
    m: &CostMod,
    next: bool,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let (kept, once_scale) = match m.scale {
        _ if m.of != Priced::Spells => return Err("engine:seat ability".into()),
        Scale::Fixed => (false, Scale::Fixed),
        Scale::PerControlled(t) if !m.increase && m.who == Who::You => {
            (false, Scale::PerControlled(t))
        }
        Scale::Number(_) if !m.increase && m.who == Who::You => (true, Scale::Fixed),
        _ => return Err("engine:seat ability".into()),
    };
    let once = CostMod {
        scale: once_scale,
        ..m.clone()
    };
    row(&once, st, rows)?;
    if let Some(r) = rows.mods.last_mut().filter(|_| kept) {
        if r.flags & flag::TARGETING != 0 || r.nth != 0 {
            return Err("engine:cost modifier number".into());
        }
        r.flags |= flag::PER_NUMBER;
    }
    if let Some(r) = rows.mods.last_mut().filter(|_| next) {
        // What was a target, or the zone it was cast from, is not asked of a spell that was cast.
        if r.flags & flag::TARGETING != 0 || r.filter.reads_cast_from() || r.grant != 0 {
            return Err("engine:next spell cost".into());
        }
        r.flags |= flag::NEXT_SPELL;
    }
    Ok(())
}

/// `f` as the targets' filter when it is "spells that target ..." (`!refuse`), and whether it was.
fn targets_filter(f: Filter, refuse: bool) -> (Filter, bool) {
    match f {
        Filter::HasTargetMatching(of) if !refuse => (*of, true),
        f => (f, false),
    }
}

/// Compiles a cost modifier's filter (`targeting`: targets on the battlefield;
/// `!targeting`: the spell itself, via `face_candidate`).
fn mod_filter(
    spells: &Filter,
    targeting: bool,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    let filter = crate::filter::compile_with(
        spells,
        Site::SpellCost,
        st,
        crate::filter::fills::CHOICE | gx_prog::filter::needs::PRINTED,
    )?;
    // A row is read from the battlefield, where "this spell" is no spell; a target may be "this".
    if filter
        .atoms
        .iter()
        .take(usize::from(filter.atoms_n))
        .any(|a| a.kind == atom::ATTACHED || a.kind == atom::SOURCE && !targeting)
    {
        return Err("engine:cost modifier of the spell itself".into());
    }
    Ok(filter)
}

/// The spells, the number and the tally of "the first [kind of] spell you cast each turn" (CR
/// 601.2f, 601.2i): the kind is the row's filter and also what the tally counts, so a kind that
/// is known only as the spell is paid for (its targets, a kick) refuses. 0 and 0 for any other
/// spells.
fn nth_spell(
    spells: Filter,
    m: &CostMod,
    watches: &mut Vec<gx_prog::spell::tally::Watch>,
    st: &Subtypes,
) -> Result<(Filter, u8, u16), Refusal> {
    let Filter::NthCast(kind, n) = spells else {
        return Ok((spells, 0, 0));
    };
    let grants = matches!(
        m.scale,
        Scale::GrantConvoke | Scale::GrantImprovise | Scale::GrantDelve
    );
    if m.who != Who::You || n == 0 || grants {
        return Err("engine:nth spell cast".into());
    }
    let tally = crate::routine::m1p::history::cast_tally(&kind, watches, st)?;
    Ok((*kind, n, tally))
}

/// The counter whose number a modifier takes, on the source or on the player (CR 122.1), 0 for none.
fn per_counter_of(scale: &Scale, st: &Subtypes) -> Result<u8, Refusal> {
    match *scale {
        Scale::PerSourceCounter(k) => counter::of(k, st)
            .ok()
            .filter(|&id| id != 0)
            .ok_or_else(|| "engine:cost modifier counter".to_owned()),
        Scale::PerPlayerCounter(k) => counter::seat_of(k),
        _ => Ok(0),
    }
}

/// The way to pay that a modifier grants (CR 702.51a, 702.66a, 702.126a), 0 for none.
fn grant_of(scale: &Scale) -> u8 {
    match scale {
        Scale::GrantConvoke => costmod::grant::CONVOKE,
        Scale::GrantImprovise => costmod::grant::IMPROVISE,
        Scale::GrantDelve => costmod::grant::DELVE,
        _ => 0,
    }
}

fn row_with(m: &CostMod, st: &Subtypes, rows: &mut Rows, command: bool) -> Result<(), Refusal> {
    if rows.mods.len() >= MAX_PER_FACE {
        return Err("engine:cost modifiers".into());
    }
    if m.cond.is_some() {
        return Err(CONDITION.into());
    }
    if m.of != Priced::Spells {
        return abilities::row(m, command, st, rows);
    }
    let m = &bare_spell(m)?;
    let pips = pips_of(m)?;
    let (spells, other) = if command {
        without_self(&m.spells)
    } else {
        (m.spells.clone(), false)
    };
    let (spells, nth, nth_tally) = nth_spell(spells, m, &mut rows.watches, st)?;
    if matches!(m.scale, Scale::Number(_)) && (m.increase || m.who != Who::You) {
        return Err("engine:cost modifier number".into());
    }
    let (by_number, tally) = number_of(m)?;
    if nth != 0 && by_number != 0 {
        return Err("engine:nth spell cast".into());
    }
    // CR 115.1, 601.2c, 601.2f: "spells that target <objects>" is the objects' filter, read on
    // each target of the spell once its targets are chosen (`flag::TARGETING`). The effect is
    // about the spell: it applies once however many of them pass (`flag::ONCE_PER_SPELL`).
    let (spells, targeting) = targets_filter(spells, command || m.scale != Scale::Fixed);
    let by_target = if targeting {
        flag::TARGETING | flag::ONCE_PER_SPELL
    } else {
        0
    };
    let filter = mod_filter(&spells, targeting, st)?;
    let per_counter = per_counter_of(&m.scale, st)?;
    let counted = counted_of(m, st)?;
    let per_type = match m.scale {
        Scale::PerControlled(t) if !m.increase => 1u16 << crate::filter::type_bit(t),
        Scale::PerControlled(_) => return Err("engine:cost modifier count increase".into()),
        Scale::PerCommanderCast | Scale::PerPlayerCounter(_) if m.increase => {
            return Err("engine:cost modifier count increase".into());
        }
        _ => 0,
    };
    let grant = grant_of(&m.scale);
    if grant != 0 && (m.increase || m.coloured_only || pips != [0; 8]) {
        return Err("engine:cost modifier grant pips".into());
    }
    // A coloured-only mark on an increase has no meaning: refused.
    if m.coloured_only && (m.increase || pips[GENERIC] != 0) {
        return Err("engine:cost modifier coloured only".into());
    }
    rows.mods.push(costmod::CostMod {
        flags: who_of(m.who) | flags_of(m, command, other) | by_target | by_number,
        per_counter,
        per_type,
        grant,
        pips,
        filter,
        counted,
        nth,
        tally: tally | nth_tally,
        when: 0,
        which: 0,
        floor: 0,
    });
    Ok(())
}
