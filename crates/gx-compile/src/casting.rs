//! `gx-compile::casting`: ways to cast a spell other than the printed one (CR 601.2b, 601.2f, 118.9, 702.34a) as the face's casting rows.
//!
//! One [`gx_ir::casting::Casting`] becomes one [`gx_prog::casting::Casting`]
//! record in [`Rows::records`], at most [`MAX_PER_FACE`] a face. The engine
//! takes flashback (CR 702.34a: the listing offers the cast from the
//! graveyard at the permission's cost, which stage `TOTAL` locks through
//! `origin::base`), a spell's own "costs {N} less" (`origin::self_reduction`,
//! joined to the battlefield's reductions at the listing and at `TOTAL`) and
//! a required additional cost of mana (the program's `Spell.additional`), a
//! graveyard cast at the card's own cost (CR 601.3, 113.6: the record's
//! `yard_own`, which `origin::yard` offers while the condition beside it holds).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use gx_ir::casting::{AltCost, Casting, FlashCost};
use gx_ir::cost::CostPart;
use gx_ir::effect::Mana;
use gx_ir::filter::ObjSet;
use gx_prog::casting::{self as prog, flag};
use gx_prog::spell::{GENERIC, Leg, Pips, leg};

mod per_target;
pub(crate) mod xlife;
mod yard;
pub use prog::MAX_PER_FACE;

/// Whether `cast/total.rs` locks the cost a flashback permission names
/// (`origin::base`). False: the frame would charge the printed cost, so a
/// permission at another cost is refused instead of mispriced.
pub const TOTAL_HOOK: bool = true;

/// A face's casting rows, in printed order.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    /// The records (at most [`MAX_PER_FACE`]).
    pub records: Vec<prog::Casting>,
    /// The rider on the face's alternative cost, or buyback's on its one
    /// kicker record (`prog::rider`), 0 for none (CR 702.109a, 702.152a,
    /// 702.27a), served by `Program::alt_rider`.
    pub rider: u8,
    /// The records whose number the spell's own routine counts, each by its place in `records`, and
    /// that number (CR 601.2f); `layout` compiles it.
    pub numbers: Vec<(u8, gx_ir::value::Value)>,
    /// Where the count ops of each of `numbers` stand in the spell's routine, served by
    /// `Program::cast_extra`.
    pub reads: Vec<gx_prog::spell::CountRead>,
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

pub(crate) fn pips_of(cost: &[(Option<Mana>, u8)]) -> Result<Pips, Refusal> {
    let mut pips: Pips = [0; 8];
    for &(colour, n) in cost {
        let p = pips
            .get_mut(colour.map_or(GENERIC, lane))
            .ok_or_else(|| "engine:flashback cost".to_owned())?;
        *p = p.saturating_add(n);
    }
    Ok(pips)
}

/// Appends one `r` record when not already present (CR 702.51d convoke,
/// 702.66c delve, 702.126c improvise: multiple instances are redundant).
fn push_unique(rows: &mut Rows, r: prog::Casting) -> Result<(), Refusal> {
    if rows.records.contains(&r) {
        return Ok(());
    }
    if rows.records.len() >= MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    rows.records.push(r);
    Ok(())
}

/// Appends one `flag::TAP_PAY` record when not already present (CR 702.51d,
/// 702.126c: multiple instances of convoke or improvise are redundant).
fn tap_pay(rows: &mut Rows, per_types: u16, pips: Pips) -> Result<(), Refusal> {
    push_unique(
        rows,
        prog::Casting {
            flags: flag::TAP_PAY,
            pips,
            per_types,
            ..Default::default()
        },
    )
}

/// One `{1}` counted reduction record (`PER_TYPE` or `PER_POWER`, CR 702.41a, 601.2f).
fn counted(flags: u32, per_types: u16, subtype: u16) -> prog::Casting {
    let mut pips: Pips = [0; 8];
    pips[GENERIC] = 1;
    prog::Casting {
        flags: flag::REDUCE | flags,
        pips,
        per_types,
        subtype,
        ..Default::default()
    }
}

/// The card-type mask of a count filter: card types, alone or in one `AnyOf`,
/// beside an optional `Permanent` or `Card` marker (always true of the zone
/// counted). Any other clause refuses, so no count is read wrongly.
pub(crate) fn type_mask(f: &gx_ir::filter::Filter) -> Option<u16> {
    use gx_ir::filter::Filter as F;
    match f {
        F::Type(t) => Some(1u16 << crate::filter::type_bit(*t)),
        F::AnyOf(xs) if !xs.is_empty() => xs
            .iter()
            .try_fold(0u16, |m, x| Some(m | type_mask(x).filter(|&b| b != 0)?)),
        F::AllOf(xs) => {
            let mut mask = None;
            for x in xs {
                match x {
                    F::Permanent | F::Card => {}
                    _ if mask.is_some() => return None,
                    _ => mask = Some(type_mask(x)?),
                }
            }
            mask
        }
        _ => None,
    }
}

/// "This spell costs {1} less for each <type> on the battlefield" (every
/// controller's) or "in your graveyard" (CR 601.2f, 118.7a): the counted
/// `PER_TYPE` record with `ANY_CONTROLLER` or `FROM_YARD`; a battlefield set of
/// other clauses keeps its filter. Another set refuses.
pub(crate) fn by_count(set: &ObjSet, st: &Subtypes) -> Result<prog::Casting, Refusal> {
    use gx_ir::filter::{PlayerRef, PlayerSet, Zone};
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = set
    else {
        return Err("engine:count reduction".into());
    };
    // CR 601.2f: a battlefield count the type mask cannot hold keeps the
    // compiled filter in `alt` (`Casting::filtered`); the filter names the
    // controller, so every controller's permanents reach it.
    let Some(mask) = type_mask(filter) else {
        if !matches!((zone, players), (Zone::Battlefield, None)) {
            return Err("engine:count reduction".into());
        }
        let mut r = counted(flag::PER_TYPE | flag::ANY_CONTROLLER, 0, 0);
        use crate::routine::m1p::costred;
        r.alt.filter = costred::filtered(set, st, false).map_err(|e| match e.as_str() {
            costred::COUNT => "engine:count reduction".to_owned(),
            _ => e,
        })?;
        return Ok(r);
    };
    let extra = match (zone, players) {
        (Zone::Battlefield, None) => flag::ANY_CONTROLLER,
        (Zone::Graveyard, Some(PlayerSet::One(PlayerRef::You))) => flag::FROM_YARD,
        _ => return Err("engine:count reduction".into()),
    };
    Ok(counted(flag::PER_TYPE | extra, mask, 0))
}

/// The packed record of a reduction by a number (CR 601.2f, 118.7a): a count,
/// the party size, a devotion, a scaled count, a filtered power sum or a tally.
/// `None` when no packed record holds the number and its count ops were added
/// to `rows` (`castcond::amount`).
fn reduced(
    x: &Casting,
    st: &Subtypes,
    rows: &mut Rows,
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<Option<prog::Casting>, Refusal> {
    let (packed, v) = match x {
        Casting::ReduceByCount(set) => (by_count(set, st), gx_ir::value::Value::Count(set.clone())),
        Casting::ReduceByValue(v) => (
            crate::routine::m1p::costred::reduce_by_value(v, st, watches),
            v.clone(),
        ),
        _ => return Err("engine:casting".into()),
    };
    match packed {
        Ok(r) => Ok(Some(r)),
        Err(why) => crate::routine::m1p::castcond::amount(&v, st, rows, why).map(|()| None),
    }
}

/// Most permanents an alternative cost's tap leg may ask for (`gx-core`'s
/// `costs::TAP_SET_MAX`, CR 601.2g, 601.2h).
const ALT_TAP_MAX: u16 = 4;

/// One alternative cost (CR 601.2b, 118.9): its mana parts become `pips`,
/// its one non-mana part becomes `alt` (up to [`ALT_TAP_MAX`] taps, else
/// `engine:alt tap over 4`; or a single sacrifice, non-random discard, fixed
/// life payment, or non-self move leg), and any other part or a second
/// non-mana part refuses the face. Its `{X}` and its hybrid and Phyrexian symbols (CR 107.3a, 107.4e,
/// 107.4f) stand beside the mana ([`check_symbols`]).
pub(crate) fn alternative(c: &gx_ir::cost::Cost, st: &Subtypes) -> Result<prog::Casting, Refusal> {
    let mut pips: Pips = [0; 8];
    let mut alt = prog::Casting::NONE.alt;
    let mut has_leg = false;
    let (mut x, mut symbols) = (0u8, Vec::new());
    for part in &c.parts {
        match part {
            CostPart::Mana(m) => {
                for (d, s) in pips.iter_mut().zip(crate::layout::pips(m)) {
                    *d = d.saturating_add(s);
                }
                x = x.saturating_add(m.x);
                symbols.extend(crate::mech::flex_pips(m));
            }
            CostPart::TapUntapped { .. } if !has_leg => {
                alt = crate::layout::parts::leg(part, st)?;
                if alt.n > ALT_TAP_MAX {
                    return Err("engine:alt tap over 4".into());
                }
                has_leg = true;
            }
            CostPart::Sacrifice {
                set: ObjSet::Zone { .. },
                ..
            }
            | CostPart::Discard { random: false, .. }
            | CostPart::PayLife(gx_ir::value::Value::Fixed(_))
            | CostPart::Move { .. }
            | CostPart::RevealHand
            | CostPart::PayEnergy(_)
            | CostPart::CollectEvidence(_)
            | CostPart::Behold(..)
            | CostPart::RemoveCounters {
                from: ObjSet::Zone { .. },
                ..
            }
            // CR 701.61a: a forage, the one choice of costs that is a part.
            | CostPart::OneOf(_)
                if !has_leg =>
            {
                alt = xlife::at_cast(part, st, "engine:alternative cost")?;
                has_leg = true;
            }
            _ => return Err("engine:alternative cost".into()),
        }
    }
    Ok(prog::Casting {
        flags: flag::ALTERNATIVE,
        pips,
        alt,
        x,
        symbols: prog::Symbols::of(&symbols).ok_or(SYMBOLS)?,
        ..Default::default()
    })
}

/// The refusal of a cost, paid in place of a mana cost, with symbols that the engine does not hold.
const SYMBOLS: &str = "engine:symbols of another cost";

/// Refuses the symbols of another cost ([`alternative`]) that the engine does not hold: other `{X}`
/// than the mana cost has, as one number of them is in the mana value and in the total (CR 107.3a, 202.3e), and
/// symbols beside a part that taps permanents or beside a required part (CR 118.8).
fn check_symbols(row: &crate::layout::Row) -> Result<(), Refusal> {
    let recs = &row.casting.records;
    let beside = |c: &prog::Casting| c.flags & flag::ADDITIONAL != 0 || c.choice();
    let odd = |r: &prog::Casting| {
        let x = r.x != 0 && (r.x != row.x || r.alt.filter.reads_x());
        let taps = r.alt.kind == leg::TAP_UNTAPPED || recs.iter().any(beside);
        x || (!r.symbols.all().is_empty() && taps)
    };
    if recs.iter().any(odd) {
        return Err(SYMBOLS.into());
    }
    Ok(())
}

/// Adds to `rows` a cost the face gives to other spells (CR 118.9): what an alternative cost of its own
/// would be, under a flag that no way to cast the card has.
pub(crate) fn given(
    (c, added): (&gx_ir::change::GivenCost, bool),
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let mut r = record_of(c, st)?;
    if added {
        // CR 118.8: such a cost is one part that is no mana, the same for every spell.
        if r.of_mana_value() || r.alt.kind == 0 || r.pips != [0; 8] || r.x != 0 {
            return Err("engine:cost beside a spell's own".into());
        }
        r.flags |= flag::PRINTED;
    }
    if rows.records.len() >= MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    rows.records.push(r);
    Ok(())
}

/// The record of a cost that is given to a spell rather than its mana cost (CR 118.9).
pub(crate) fn record_of(
    c: &gx_ir::change::GivenCost,
    st: &Subtypes,
) -> Result<prog::Casting, Refusal> {
    use gx_ir::change::GivenCost;
    let of_value = |kind| prog::Casting {
        flags: flag::GIVEN | flag::MANA_VALUE,
        alt: gx_prog::spell::Leg {
            kind,
            ..prog::Casting::NONE.alt
        },
        ..Default::default()
    };
    Ok(match c {
        GivenCost::Parts(c) => prog::Casting {
            flags: flag::GIVEN,
            ..alternative(c, st)?
        },
        // CR 702.185a, 702.190a: the record says which keyword it is, for the riders and the time.
        GivenCost::Keyword(k, c) => prog::Casting {
            flags: flag::GIVEN,
            beyond: alt_code(*k),
            ..alternative(c, st)?
        },
        GivenCost::Using(k) => prog::Casting {
            flags: flag::GIVEN,
            beyond: alt_code(*k),
            ..Default::default()
        },
        GivenCost::LifeOfManaValue => of_value(leg::LIFE),
        GivenCost::EnergyOfManaValue => of_value(gx_prog::spell_legs::PAY_ENERGY),
        GivenCost::ManaOfManaValue => of_value(prog::Casting::NONE.alt.kind),
    })
}

/// The record of `n` generic mana that a spell costs more than its own cost (CR 601.2f).
pub(crate) fn more(n: u8) -> prog::Casting {
    let mut r = prog::Casting {
        flags: flag::GIVEN | flag::PRINTED,
        ..Default::default()
    };
    // Wrong compile (scenario mutant, CR 601.2f): the spell costs one mana more, whatever the text says.
    r.pips[gx_prog::spell::GENERIC] = match crate::toggle::on("permit-costs-one-more") {
        true => 1,
        false => n,
    };
    r
}

/// Compiles the way to cast `x` of a face with the mana cost `own` into `row`: that cost is a part
/// of some ways ([`yard::permission`]), and nothing to the others.
pub(crate) fn of_face(
    x: &Casting,
    own: Option<&gx_ir::cost::ManaCost>,
    st: &Subtypes,
    row: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    match yard::permission(x, own, st, &mut row.casting) {
        Some(r) => r,
        None => row_with_watches(x, st, &mut row.casting, Some(&mut row.watches)),
    }
}

/// Compiles a way to cast `x` into `rows`.
pub fn row(x: &Casting, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    row_with_watches(x, st, rows, None)
}

/// The row of `flags` with the mana `m`.
fn mana_row(flags: u32, m: &[(Option<Mana>, u8)]) -> Result<prog::Casting, Refusal> {
    Ok(prog::Casting {
        flags,
        pips: pips_of(m)?,
        ..Default::default()
    })
}

/// Compiles a way to cast `x` into `rows`, recording any watched-tally filters in `watches`.
pub(crate) fn row_with_watches(
    x: &Casting,
    st: &Subtypes,
    rows: &mut Rows,
    watches: Option<&mut Vec<gx_prog::spell::tally::Watch>>,
) -> Result<(), Refusal> {
    let r = match x {
        Casting::Flashback(FlashCost::Printed) => prog::Casting {
            flags: flag::FLASHBACK | flag::PRINTED,
            pips: [0; 8],
            ..Default::default()
        },
        Casting::Flashback(FlashCost::Mana(_)) if !TOTAL_HOOK => {
            return Err("engine:flashback cost".into());
        }
        Casting::Flashback(FlashCost::Mana(m)) => prog::Casting {
            flags: flag::FLASHBACK,
            pips: pips_of(m)?,
            ..Default::default()
        },
        Casting::Flashback(FlashCost::Cost(c)) => yard::flashback_cost(c, st, rows)?,
        Casting::BeamMeUp(c) => yard::beam_me_up(c, st, rows)?,
        Casting::Harmonize(c) => yard::harmonize(c, st, rows)?,
        Casting::ReduceSelf(m) => mana_row(flag::REDUCE, m)?,
        Casting::AdditionalMana(m) => mana_row(flag::ADDITIONAL, m)?,
        Casting::Affinity(t) => counted(flag::PER_TYPE, 1u16 << crate::filter::type_bit(*t), 0),
        Casting::AffinitySubtype(s) => counted(flag::PER_TYPE, 0, st.id(s)?),
        Casting::Kicker(_) | Casting::Multikicker(_) | Casting::KickerCost(_) => kick(x, st, rows)?,
        Casting::ReduceByCount(_) | Casting::ReduceByValue(_) => {
            match reduced(x, st, rows, watches)? {
                Some(r) => r,
                None => return Ok(()),
            }
        }
        Casting::ReduceByPower(t) => {
            counted(flag::PER_POWER, 1u16 << crate::filter::type_bit(*t), 0)
        }
        // These write `rows` themselves (`pushed`).
        Casting::Convoke
        | Casting::If(..)
        | Casting::ReducePerOpponent(_)
        | Casting::OnlyIf(_)
        | Casting::Noted(_)
        | Casting::Improvise
        | Casting::Delve
        | Casting::Retrace
        | Casting::JumpStart
        | Casting::Escape(_)
        | Casting::YardCost(_)
        | Casting::OwnFrom(..)
        | Casting::YardMutate
        | Casting::YardAlt
        | Casting::Mayhem(_)
        | Casting::MayhemLand
        | Casting::Disturb(_)
        | Casting::MoreThanMeetsTheEye(_)
        | Casting::DashRider
        | Casting::BlitzRider
        | Casting::BuybackRider
        | Casting::WarpRider
        | Casting::SneakRider
        | Casting::FlashUntilCleanup
        | Casting::XAtMostToughness
        | Casting::OptionalOr(..)
        | Casting::OptionalEach(..)
        | Casting::AltKeyword(_) => return pushed(x, st, rows),
        // CR 601.2b, 118.9: one card offers one alternative cost.
        Casting::AlternativeCost(c) => only_alternative(c, st, rows)?,
        // CR 702.96a, 702.148a, 118.9: overload and cleave alternative mana costs.
        Casting::Overload(m) | Casting::Cleave(m) => only_alternative_mana(m, x, rows)?,
        // CR 702.42a, 118.8: entwine optional additional cost on a modal spell.
        Casting::Entwine(c) => entwine(c, st, rows)?,
        // CR 601.2b, 601.2h, 118.8: a required discard or sacrifice, paid while casting.
        Casting::AdditionalCost(c) => match &c.parts[..] {
            // CR 701.61a: a forage is one part, though it's paid one way of two.
            [part @ CostPart::OneOf(ways)] if crate::layout::parts::leg(part, st).is_err() => {
                return choice(ways, st, rows);
            }
            _ => additional_cost(c, st, rows)?,
        },
        // CR 601.3, 117.1a: one face names one turn it may be cast from.
        // CR 601.3c, 702.8a: cast as though it had flash for a surcharge,
        // one permission a face.
        Casting::FlashFor(m) => flash_for(m, rows)?,
        Casting::FlashWith(p) => flash_with(p, st, rows)?,
        Casting::OnlyAfterTurn(n) => after_turn(*n, rows)?,
        // CR 601.3, 508.1: a restriction that every way to cast the card reads.
        Casting::OnlyWhenAttacked => flag_only(flag::WHEN_ATTACKED, 0),
        Casting::OnlyCombatWindow(w) => combat_window_row(*w),
        // CR 601.2c, 601.2f, 118.9d: additional cost paid once per target past `beyond`.
        Casting::PerTarget { cost, beyond } => per_target::row(cost, *beyond)?,
    };
    if rows.records.len() >= MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    rows.records.push(r);
    Ok(())
}

/// The ways to cast `x` that write `rows` themselves: "cast this only if", convoke (CR 702.51a,
/// 702.51d: coloured and generic mana by tapping creatures), improvise (CR
/// 702.126a, 702.126c: generic mana by tapping artifacts), delve (CR 702.66a,
/// 702.66c: generic mana by exiling cards from the caster's graveyard), and
/// dash's, blitz's or buyback's rider, which names the face's one alternative
/// or kicker record, compiled before it, and adds no record (CR 702.109a,
/// 702.152a, 702.27a).
fn pushed(x: &Casting, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    match x {
        Casting::XAtMostToughness => xlife::at_most_toughness(rows),
        Casting::FlashUntilCleanup => flash_until_cleanup(rows),
        Casting::Convoke => tap_pay(
            rows,
            crate::layout::types::CREATURE,
            [1, 1, 1, 1, 1, 0, 0, 1],
        ),
        Casting::Improvise => tap_pay(
            rows,
            crate::layout::types::ARTIFACT,
            [0, 0, 0, 0, 0, 0, 0, 1],
        ),
        Casting::Delve => push_unique(
            rows,
            prog::Casting {
                flags: flag::DELVE,
                pips: [0, 0, 0, 0, 0, 0, 0, 1],
                ..Default::default()
            },
        ),
        // CR 601.2f, 118.7, 118.9: a reduction or an alternative cost while a condition holds.
        Casting::If(k, rule) => crate::routine::m1p::costred::conditional_row(k, rule, st, rows),
        // CR 702.125a: a reduction for each opponent still in the game.
        Casting::ReducePerOpponent(m) => crate::routine::m1p::castcond::per_opponent(m, st, rows),
        // CR 601.3: a condition beside a record that says nothing else.
        Casting::OnlyIf(c) => crate::routine::m1p::castcond::only_if(c, st, rows),
        // CR 601.2i, 118.8b: an optional cost, and a condition noted as the spell becomes cast.
        Casting::OptionalEach(c, less) => each(c, less, st, rows),
        Casting::OptionalOr(c, k) => {
            let cost = kick(&Casting::KickerCost(c.clone()), st, rows)?;
            crate::routine::m1p::castcond::noted(cost, k, st, rows)
        }
        Casting::Noted(k) => {
            let note = prog::Casting {
                subtype: prog::Casting::NOTE,
                ..Default::default()
            };
            crate::routine::m1p::castcond::noted(note, k, st, rows)
        }
        Casting::Retrace => yard::retrace(rows),
        Casting::MayhemLand => yard::mayhem_land(rows),
        Casting::JumpStart => yard::jump_start(rows),
        Casting::Escape(c) => yard::escape(c, st, rows),
        Casting::YardCost(c) => yard::yard_cost(c, st, rows, 0),
        Casting::Mayhem(c) => yard::yard_cost(c, st, rows, prog::Casting::MAYHEM),
        Casting::YardMutate => yard::mutate(rows),
        Casting::YardAlt => yard::alt_only(rows),
        Casting::Disturb(c) => yard::yard_cost(c, st, rows, prog::Casting::DISTURB),
        Casting::MoreThanMeetsTheEye(c) => yard::converted(c, st, rows),
        Casting::AltKeyword(k) => alt_keyword(*k, rows),
        _ => rider(x, rows),
    }
}

/// The face's one flash-for permission at the surcharge `m` (CR 601.3c,
/// 702.8a); a second refuses `engine:flash for count`.
fn flash_for(m: &[(Option<Mana>, u8)], rows: &Rows) -> Result<prog::Casting, Refusal> {
    if rows.records.iter().any(prog::Casting::flash_for) {
        return Err("engine:flash for count".into());
    }
    Ok(prog::Casting {
        flags: flag::FLASH_FOR,
        pips: pips_of(m)?,
        ..Default::default()
    })
}

/// [`flash_for`] with a part that is no mana, never beside a required one: a cast asks for one of the two there
/// (`gx-core` `cast::costs::own_legs`).
fn flash_with(part: &CostPart, st: &Subtypes, rows: &Rows) -> Result<prog::Casting, Refusal> {
    let beside = |r: &prog::Casting| {
        r.choice() || r.per_target() || r.flags & flag::ADDITIONAL != 0 && r.alt.kind != 0
    };
    if rows.records.iter().any(beside) {
        return Err("engine:flash cost".into());
    }
    Ok(prog::Casting {
        alt: crate::layout::parts::leg(part, st)?,
        ..flash_for(&[], rows)?
    })
}

/// The face's own permission to be cast as though it had flash, for no surcharge, with the cleanup step's sacrifice as the
/// face's one rider (CR 601.3, 702.8a, 603.7).
fn flash_until_cleanup(rows: &mut Rows) -> Result<(), Refusal> {
    if rows.rider != 0 || rows.records.len() >= MAX_PER_FACE {
        return Err("engine:alt rider".into());
    }
    rows.records.push(flash_for(&[], rows)?);
    rows.rider = prog::rider::OWN_FLASH;
    Ok(())
}

/// The face's one turn bound, from its caster's `n`-th turn on (CR 601.3,
/// 117.1a); `n` below 2 or a second bound refuses `engine:cast turn bound`.
fn after_turn(n: u8, rows: &Rows) -> Result<prog::Casting, Refusal> {
    if n < 2 || rows.records.iter().any(|r| r.after_turn() != 0) {
        return Err("engine:cast turn bound".into());
    }
    Ok(prog::Casting {
        min_turns: n,
        ..Default::default()
    })
}

/// The face's one alternative cost `c` (CR 601.2b, 118.9): a second one, or
/// one beside a kicker's sacrifice leg (paid by the same stage, one leg a
/// cast), refuses `engine:alternative cost`.
fn only_alternative(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &Rows,
) -> Result<prog::Casting, Refusal> {
    if rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0 || r.retrace() || r.jump_start())
    {
        return Err("engine:alternative cost".into());
    }
    alternative(c, st)
}

/// One mana-only alternative cost (`Overload`, `Cleave`; CR 118.9, 702.96a,
/// 702.148a): at most one alternative cost per face, never beside another
/// alternative cost or non-mana casting leg.
fn only_alternative_mana(
    m: &[(Option<Mana>, u8)],
    x: &Casting,
    rows: &Rows,
) -> Result<prog::Casting, Refusal> {
    if rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0)
    {
        return Err("engine:alternative cost".into());
    }
    // Wrong compiles (CR 702.96a): the overload cost compiles free, or one
    // generic mana less than printed.
    let mut pips = pips_of(m)?;
    if crate::toggle::on("overload-cost-free") {
        pips = [0; 8];
    }
    if crate::toggle::on("overload-cost-one-less") {
        pips[GENERIC] = pips[GENERIC].saturating_sub(1);
    }
    Ok(prog::Casting {
        flags: flag::ALTERNATIVE,
        pips,
        beyond: alt_code(match x {
            Casting::Cleave(_) => AltCost::Cleave,
            _ => AltCost::Overload,
        }),
        ..Default::default()
    })
}

/// The code of the alternative cost `k`, as `facts::ALT` holds the one a spell was cast for and
/// each question for one names it (CR 118.9, 601.2b).
pub(crate) const fn alt_code(k: AltCost) -> u8 {
    match k {
        AltCost::Evoke => prog::alt::EVOKE,
        AltCost::Impending => prog::alt::IMPENDING,
        AltCost::Dash => prog::alt::DASH,
        AltCost::Blitz => prog::alt::BLITZ,
        AltCost::Warp => prog::alt::WARP,
        AltCost::Sneak => prog::alt::SNEAK,
        AltCost::Spectacle => prog::alt::SPECTACLE,
        AltCost::Surge => prog::alt::SURGE,
        AltCost::Freerunning => prog::alt::FREERUNNING,
        AltCost::WebSlinging => prog::alt::WEB_SLINGING,
        AltCost::Overload => prog::alt::OVERLOAD,
        AltCost::Cleave => prog::alt::CLEAVE,
        AltCost::Escape => prog::alt::ESCAPE,
        AltCost::Mayhem => prog::alt::MAYHEM,
        AltCost::Madness => prog::alt::MADNESS,
        AltCost::Foretell => prog::alt::FORETELL,
        AltCost::OwnYard => prog::alt::OWN_YARD,
        AltCost::Prowl => prog::alt::PROWL,
    }
}

/// Names the face's one alternative cost, compiled before it, by its keyword (CR 118.9).
fn alt_keyword(k: AltCost, rows: &mut Rows) -> Result<(), Refusal> {
    let rec = rows.records.iter_mut().find(|r| r.alternative());
    let rec = rec.filter(|r| r.beyond == 0);
    rec.ok_or("engine:alternative cost keyword")?.beyond = alt_code(k);
    Ok(())
}

/// The rider `x` (dash's, blitz's, warp's or sneak's) on the face's one alternative cost (CR
/// 702.109a, 702.152a): a face with no alternative cost yet, or with a rider
/// already, refuses `engine:alt rider`. Buyback's goes to [`buyback`].
fn rider(x: &Casting, rows: &mut Rows) -> Result<(), Refusal> {
    if matches!(x, Casting::BuybackRider) {
        return buyback(rows);
    }
    if rows.rider != 0 || !rows.records.iter().any(prog::Casting::alternative) {
        return Err("engine:alt rider".into());
    }
    rows.rider = match x {
        Casting::DashRider => prog::rider::DASH,
        Casting::BlitzRider => prog::rider::BLITZ,
        Casting::SneakRider => prog::rider::SNEAK,
        _ => prog::rider::WARP,
    };
    Ok(())
}

/// Buyback's rider on the face's one kicker record, compiled before it (CR
/// 702.27a): the engine reads kick bit 0 as "the buyback cost was paid", so
/// the face has exactly one kick record and no multikicker, and no other
/// rider; anything else refuses `engine:buyback`. A kicker after it refuses
/// in [`kick`], so the bit is never shared with a real kicker (CR 702.33d).
fn buyback(rows: &mut Rows) -> Result<(), Refusal> {
    let kicks = rows.records.iter().filter(|r| r.is_kick()).count();
    if rows.rider != 0 || kicks != 1 || rows.records.iter().any(|r| r.multikicker() || r.entwine())
    {
        return Err("engine:buyback".into());
    }
    rows.rider = prog::rider::BUYBACK;
    Ok(())
}

/// The record of a required additional cost with one non-mana part — discard,
/// sacrifice, life payment, tap of untapped permanents, or zone move (CR
/// 601.2b, 601.2h, 118.3, 118.8): its one mana part becomes `pips` (added to
/// the total like [`Casting::AdditionalMana`]), its other part the `alt` leg
/// stage `COSTS` pays. One leg a face (the stage pays one), never beside an
/// alternative cost or a kicker's own leg; any other part refuses the face.
fn additional_cost(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &Rows,
) -> Result<prog::Casting, Refusal> {
    let bad = || "engine:additional cost part".to_owned();
    if rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0 || r.retrace() || r.jump_start())
    {
        return Err("engine:additional cost count".into());
    }
    let mut pips: Pips = [0; 8];
    let mut alt = None;
    for part in &c.parts {
        match part {
            CostPart::Mana(m) | CostPart::Helped { mana: m, .. }
                if pips == [0; 8] && m.x == 0 && m.flex.is_empty() =>
            {
                pips = crate::layout::pips(m);
                alt = crate::layout::parts::with_helpers(alt, part)?;
            }
            // CR 107.3a, 701.67a: the X that is announced, which is no mana of the record.
            CostPart::Helped { mana, .. } if pips == [0; 8] && mana.x == 1 => {
                alt = crate::layout::parts::with_helpers(alt, part)?;
            }
            CostPart::Mana(_) => return Err(bad()),
            p if alt.is_none() && xlife::is_x(p) => alt = Some(xlife::leg(p, st)?),
            p if alt.is_none() => alt = Some(xlife::at_cast(p, st, &bad())?),
            _ => return Err(bad()),
        }
    }
    Ok(prog::Casting {
        flags: flag::ADDITIONAL,
        pips,
        alt: alt.ok_or_else(bad)?,
        ..Default::default()
    })
}

/// The records of a required additional cost that is paid one of `ways` ("sacrifice a creature or pay {3}", CR
/// 601.2b, 118.8), in printed order: one for each, with its mana and its part that is no mana. Never beside a
/// kicker, an alternative cost or a part that is always paid.
fn choice(ways: &[gx_ir::cost::Cost], st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let beside = |r: &prog::Casting| r.alternative() || r.alt.kind != 0 || r.is_kick();
    if rows.records.iter().any(beside) || rows.records.len() + ways.len() > MAX_PER_FACE {
        return Err("engine:additional cost count".into());
    }
    for way in ways {
        let (pips, alt) = optional_cost(way, st, "engine:additional cost choice")?;
        rows.records.push(prog::Casting {
            flags: flag::CHOICE,
            pips,
            alt: alt.unwrap_or(prog::Casting::NONE.alt),
            ..Default::default()
        });
    }
    Ok(())
}

/// The record of an optional cost `c` that is paid any number of times, for `less` less each (CR 118.8b, 601.2b,
/// 601.2f): one of its objects a time. Its number stands where the way of a cost choice does.
fn each(
    c: &gx_ir::cost::Cost,
    less: &[(Option<Mana>, u8)],
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let why = "engine:additional cost paid any number of times";
    let beside =
        |r: &prog::Casting| r.alternative() || r.alt.kind != 0 || r.is_kick() || r.choice();
    let (mana, alt) = optional_cost(c, st, why)?;
    let alt = alt.filter(|l| l.n == 1 && mana == [0; 8]).ok_or(why)?;
    if rows.records.iter().any(beside) || rows.records.len() >= MAX_PER_FACE || rows.rider != 0 {
        return Err("engine:additional cost count".into());
    }
    rows.records.push(prog::Casting {
        flags: flag::CHOICE | flag::REDUCE | flag::MULTI,
        pips: pips_of(less)?,
        alt,
        ..Default::default()
    });
    Ok(())
}

/// The mana and the one part that is no mana of a cost `c` a cast pays if its caster chooses it (CR 601.2b,
/// 601.2h, 118.8, 702.33a);
/// any other cost is refused, `why` where its part has no name for it.
fn optional_cost(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    why: &str,
) -> Result<(Pips, Option<Leg>), Refusal> {
    let (mut pips, mut alt) = (None, None);
    for part in &c.parts {
        match part {
            CostPart::Mana(m) | CostPart::Helped { mana: m, .. }
                if pips.is_none() && m.x == 0 && m.flex.is_empty() =>
            {
                pips = Some(crate::layout::pips(m));
                alt = crate::layout::parts::with_helpers(alt, part)?;
            }
            CostPart::Mana(_) => return Err(why.into()),
            p if alt.is_none() => alt = Some(xlife::at_cast(p, st, why)?),
            _ => return Err(why.into()),
        }
    }
    if pips.is_none() && alt.is_none() {
        return Err(why.into());
    }
    Ok((pips.unwrap_or([0; 8]), alt))
}

/// The record of an optional additional cost with a part that is no mana (CR 702.33a, 118.3): kicker, conspire,
/// bargain, teamwork.
fn kick_cost(c: &gx_ir::cost::Cost, st: &Subtypes) -> Result<prog::Casting, Refusal> {
    let why = "engine:kicker non-mana cost";
    let (pips, alt) = optional_cost(c, st, why)?;
    Ok(prog::Casting {
        flags: flag::KICK,
        pips,
        alt: alt.ok_or(why)?,
        ..Default::default()
    })
}

/// The record of a kicker or multikicker `x` (CR 702.33a-c) beside the face's
/// earlier `rows`.
fn kick(x: &Casting, st: &Subtypes, rows: &Rows) -> Result<prog::Casting, Refusal> {
    // A cost choice's answer shares the kick flags' word.
    if rows.records.iter().any(prog::Casting::choice) {
        return Err("engine:additional cost count".into());
    }
    // CR 702.27a: buyback holds kick bit 0 alone (`buyback`).
    if rows.rider == prog::rider::BUYBACK {
        return Err("engine:buyback".into());
    }
    // CR 702.42a: entwine holds kick bit 0 alone (`entwine`).
    if rows.records.iter().any(prog::Casting::entwine) {
        return Err("engine:entwine".into());
    }
    Ok(match x {
        Casting::Kicker(m) => {
            // CR 702.33: at most two kicker costs, never beside a multikicker.
            if rows.records.iter().filter(|r| r.kicker()).count() >= 2
                || rows.records.iter().any(prog::Casting::multikicker)
            {
                return Err("engine:kicker count".into());
            }
            prog::Casting {
                flags: flag::KICK,
                pips: pips_of(m)?,
                ..Default::default()
            }
        }
        // CR 702.33c: one multikicker record a face, never beside a kicker.
        Casting::Multikicker(m) => {
            if rows.records.iter().any(prog::Casting::is_kick) {
                return Err("engine:kicker count".into());
            }
            prog::Casting {
                flags: flag::MULTI,
                pips: pips_of(m)?,
                ..Default::default()
            }
        }
        // CR 702.33a, 118.3, 601.2h: a kicker whose cost sacrifices permanents,
        // with the mana part (if any) in `pips` and the sacrifice as the
        // record's `alt` leg, which stage `COSTS` pays when the kick is paid.
        Casting::KickerCost(c) => {
            // At most two kickers, never beside a multikicker; one sacrifice
            // a face (the stage pays one leg), never beside an alternative
            // cost's own leg.
            if rows.records.iter().filter(|r| r.kicker()).count() >= 2
                || rows.records.iter().any(prog::Casting::multikicker)
                || rows
                    .records
                    .iter()
                    .any(|r| r.alt.kind != 0 || r.retrace() || r.jump_start())
            {
                return Err("engine:kicker count".into());
            }
            kick_cost(c, st)?
        }
        _ => return Err("engine:kicker".into()),
    })
}

/// The record of an entwine optional additional cost `c` (CR 702.42a, 118.8):
/// a fixed-pip mana cost, a sacrifice of permanents the caster controls, or
/// both; holds kick bit 0 alone, never beside a kicker, multikicker, buyback,
/// cost choice, or another entwine, and a sacrifice leg never beside another
/// non-mana casting leg.
fn entwine(c: &gx_ir::cost::Cost, st: &Subtypes, rows: &Rows) -> Result<prog::Casting, Refusal> {
    if rows.records.iter().any(|r| r.is_kick() || r.choice()) || rows.rider == prog::rider::BUYBACK
    {
        return Err("engine:entwine".into());
    }
    let (pips, alt) = optional_cost(c, st, "engine:entwine cost")?;
    if alt.is_some()
        && rows
            .records
            .iter()
            .any(|r| r.alternative() || r.alt.kind != 0 || r.retrace() || r.jump_start())
    {
        return Err("engine:entwine".into());
    }
    Ok(prog::Casting {
        flags: flag::KICK | flag::ENTWINE,
        pips,
        alt: alt.unwrap_or(prog::Casting::NONE.alt),
        ..Default::default()
    })
}

/// Validates face-level invariants after spell modes are compiled (CR 702.42a:
/// entwine requires a modal spell with at least two modes and no surcharge).
pub(crate) fn finish(row: &crate::layout::Row) -> Result<(), Refusal> {
    if row.casting.records.iter().any(prog::Casting::entwine)
        && (row.modes < 2 || row.mode_pick.surcharge != [0; 8])
    {
        return Err("engine:entwine".into());
    }
    // One field says that a spell was a foretold card or which alternative cost it was cast for (CR
    // 702.143c, 118.9), and a foretold card may be cast for either.
    if row.mech.foretell.is_some() && row.casting.records.iter().any(prog::Casting::alternative) {
        return Err("engine:foretell beside an alternative cost".into());
    }
    check_symbols(row)?;
    xlife::check_alt(row)
}

/// A `Casting` record holding only `flags` and `window`.
fn flag_only(flags: u32, window: u8) -> prog::Casting {
    prog::Casting {
        flags,
        window,
        ..Default::default()
    }
}

/// A `Casting` record holding a combat timing window (CR 506.8, 506.8a-506.8e).
fn combat_window_row(w: gx_ir::casting::CombatWindow) -> prog::Casting {
    flag_only(flag::COMBAT_WINDOW, combat_window_code(w))
}

/// The engine's `combat_window` code for an IR [`gx_ir::casting::CombatWindow`]
/// (CR 506.8, 506.8a-506.8e, 506.8g).
pub(crate) const fn combat_window_code(w: gx_ir::casting::CombatWindow) -> u8 {
    use gx_ir::casting::CombatWindow as W;
    use prog::combat_window as C;
    match w {
        W::DuringCombat => C::DURING_COMBAT,
        W::YourTurnBeforeAttackers => C::YOUR_TURN_BEFORE_ATTACKERS,
        W::BeforeCombatDamage => C::BEFORE_COMBAT_DAMAGE,
        W::During(p, t) => during_code(p, t),
    }
}

/// The `combat_window` code of a part of the turn in the turns named: the one
/// number a cast limit, an activation limit and a condition carry.
pub(crate) const fn during_code(p: gx_ir::casting::Period, t: gx_ir::casting::Turns) -> u8 {
    period_code(p) | turns_code(t)
}

/// [`during_code`] as the value of a trigger's `cond::STEP` row (CR 500.1, 603.4).
pub(crate) const fn during_row(p: gx_ir::casting::Period, t: gx_ir::casting::Turns) -> i16 {
    gx_prog::spell::cond::IN_WINDOW | during_code(p, t) as i16
}

/// The `combat_window` code of a part of the turn (CR 500.1, 506.8).
const fn period_code(p: gx_ir::casting::Period) -> u8 {
    use gx_ir::casting::Period as P;
    use prog::combat_window as C;
    match p {
        P::Turn => C::NONE,
        P::Step(s) => C::STEP | crate::layout::parts::step_id(s),
        P::Combat => C::DURING_COMBAT,
        P::NotCombat => C::NOT_COMBAT,
        P::BeforeBlockers => C::BEFORE_BLOCKERS,
        P::BeforeEndOfCombat => C::BEFORE_END_COMBAT,
        P::AfterUpkeep => C::AFTER_UPKEEP,
        P::BeforeEndStep => C::BEFORE_END_STEP,
        P::Main => C::MAIN,
        P::FirstCombat => C::FIRST_COMBAT,
        P::CombatBeforeBlockers => C::DURING_COMBAT_BEFORE_BLOCKERS,
        P::CombatAfterBlockers => C::DURING_COMBAT_AFTER_BLOCKERS,
        P::BeforeAttackers => C::BEFORE_ATTACKERS,
        P::BeforeCombat => C::BEFORE_COMBAT,
        P::AfterCombat => C::AFTER_COMBAT,
        P::BeforeCombatOrBeforeBlockers => C::BEFORE_COMBAT_OR_BEFORE_BLOCKERS,
        P::FirstEndStep => C::FIRST_END_STEP,
        P::ExtraTurn => C::EXTRA_TURN,
    }
}

/// The rider bit of whose turns a period is in (CR 102.1).
const fn turns_code(t: gx_ir::casting::Turns) -> u8 {
    use gx_ir::casting::Turns as T;
    match t {
        T::Any => 0,
        T::Yours => prog::combat_window::YOURS,
        T::Opponents => prog::combat_window::OPPONENTS,
    }
}
