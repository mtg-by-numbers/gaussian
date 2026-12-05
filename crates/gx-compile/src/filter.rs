//! `gx-compile::filter`: filter to signature clauses + residual; read-sets.
//!
//! An IR [`Filter`] is pushed to negation normal form and expanded to its
//! disjunctive form (02 "Filter compile"). Each conjunction becomes one
//! [`Clause`]: type, supertype, colour, zone, status and keyword literals
//! set `mask` and `want` bits; "you control", "an opponent controls" and
//! their owner forms become the clause's context patch; power, toughness
//! and mana value comparisons become residual [`Atom`]s. A contradictory
//! conjunction is dropped. Literals the engine cannot test yet refuse the
//! filter with an `engine:` kind (a number that is neither a constant nor
//! the announced X, which an atom reads through the context), and
//! more than four clauses refuse with `compile:filter clauses`. A subtype
//! becomes a residual atom on its program id ([`Subtypes`], CR 205.3), and
//! "another" outside a spell's target an atom on the source (CR 109.2).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::filter::{CardType, Colour, Filter, ObjRef, Prop, Relation, Supertype, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{
    self as pf, Atom, Clause, MAX_ATOMS, MAX_CLAUSES, Operand, atom, cmp, defender, needs, patch,
    sig, status,
};

use crate::layout::keyword_bit;

mod operand;
mod operand_read;
mod operand_reg;
mod operand_x;
mod relation;
pub(crate) use relation::forward_ref;
mod subtypes;
pub use subtypes::Subtypes;

/// A compile refusal: an `engine:` or `compile:` kind name.
pub type Refusal = String;

/// Where a filter is tested: what "this object" can be there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Site {
    /// A spell's target: the source is on the stack, so "another" holds
    /// for any object outside the stack (CR 115.5).
    SpellTarget,
    /// A routine op's filter operand (a search, a choice, a test): its
    /// registers and the announced X are in the frame (CR 608.2h).
    Routine,
    /// A cost's object filter ("sacrifice a creature with mana value X").
    Cost,
    /// A static ability's scope, walked on every state change (CR 611.3a).
    Static,
    /// A trigger's subject filter (CR 603.2).
    TriggerSubject,
    /// A combat restriction or requirement (CR 508.1, 509.1).
    Combat,
    /// Anywhere else: an ability's target, or a filter with no site of its own.
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Lit {
    /// `sig & mask == want` over these bits.
    Sig(u128, u128),
    /// A context patch.
    Patch(u8),
    /// A residual atom.
    Atom(u8, u8, i16),
    /// Always holds.
    True,
}

type Dnf = Vec<Vec<Lit>>;

/// What one filter's literals collect while the DNF is built: the subtype
/// sets its [`atom::SUBTYPE_IN`] literals name, by index until placement turns
/// each into a run of the filter (CR 205.3); the value operands its compares
/// read ([`operand`]); and the values a routine computed into registers
/// before its op, which a routine site's compares read (CR 608.2h).
#[derive(Default)]
pub(crate) struct Scratch<'a> {
    sets: std::cell::RefCell<Vec<Vec<u16>>>,
    ops: std::cell::RefCell<Vec<Operand>>,
    /// Whether an atom reads the announced X (an unstored operand 0).
    x: std::cell::Cell<bool>,
    /// `(value, register)` pairs a routine computed before the op.
    pub(crate) regs: &'a [(Value, u8)],
}

/// The `needs` bits ([`needs::X`], [`needs::OPERANDS`], [`needs::TARGETS`])
/// the engine fills at each kind of site, so a filter compiled there may read
/// them. A filter that reads one its site does not fill refuses: `compile`
/// fills none. Each operand lane owns its own constant in its own file.
pub mod fills {
    use super::{needs, operand_read, operand_reg, operand_x, relation};

    /// A spell's or an ability's target spec, at choice, at castability and on
    /// resolution (CR 601.2c, 602.2b, 603.3d, 608.2b).
    pub const TARGET: u16 =
        operand_x::AT_TARGET | operand_read::AT_TARGET | relation::AT_TARGET | needs::DEFENDING;
    /// A cost leg's object filter, at payment (CR 601.2h).
    pub const COST: u16 = operand_x::AT_COST;
    /// A blocking restriction, as blockers are declared (CR 509.1b).
    pub const COMBAT: u16 = operand_read::AT_COMBAT;
    /// A routine op's filter operand, once as the effect applies (CR 608.2h).
    pub const ROUTINE: u16 = needs::X | operand_reg::AT_ROUTINE | relation::AT_ROUTINE;
}

/// A residual atom before placement: kind, comparison, constant.
type RawAtom = (u8, u8, i16);

/// One conjunction's clause and its residual atoms.
type Conj = (Clause, Vec<RawAtom>);

/// The 02-signature bit of a card type.
pub const fn type_bit(t: CardType) -> u32 {
    t as u32
}

fn bit(at: u32) -> u128 {
    1u128 << at
}

fn sig_lit(at: u32, neg: bool) -> Lit {
    Lit::Sig(bit(at), if neg { 0 } else { bit(at) })
}

const fn supertype_bit(s: Supertype) -> u32 {
    s as u32
}

const fn colour_bit(c: Colour) -> u32 {
    c as u32
}

/// The zone code of the 02-signature `zone` byte.
pub const fn zone_code(z: Zone) -> u32 {
    z as u32
}

fn invert(c: Cmp) -> Cmp {
    match c {
        Cmp::Eq => Cmp::Ne,
        Cmp::Ne => Cmp::Eq,
        Cmp::Lt => Cmp::Ge,
        Cmp::Le => Cmp::Gt,
        Cmp::Gt => Cmp::Le,
        Cmp::Ge => Cmp::Lt,
    }
}

fn cmp_code(c: Cmp) -> u8 {
    match c {
        Cmp::Eq => cmp::EQ,
        Cmp::Ne => cmp::NE,
        Cmp::Lt => cmp::LT,
        Cmp::Le => cmp::LE,
        Cmp::Gt => cmp::GT,
        Cmp::Ge => cmp::GE,
    }
}

/// The residual atom kind of a compared property.
fn prop_atom(p: Prop) -> u8 {
    match p {
        Prop::Power => atom::POWER,
        Prop::Toughness => atom::TOUGHNESS,
        Prop::ManaValue => atom::MANA_VALUE,
    }
}

fn relation_patch(r: Relation, owner: bool, neg: bool) -> u8 {
    let you = (r == Relation::You) != neg;
    match (owner, you) {
        (false, true) => patch::CTRL_EQ,
        (false, false) => patch::CTRL_NE,
        (true, true) => patch::OWNER_EQ,
        (true, false) => patch::OWNER_NE,
    }
}

fn keyword_at(k: Keyword) -> Result<u32, Refusal> {
    let m = keyword_bit(k);
    if m == 0 {
        return Err("engine:keyword bit".into());
    }
    Ok(sig::KEYWORDS + m.trailing_zeros())
}

fn literal(
    f: &Filter,
    neg: bool,
    site: Site,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    let st = |b: u32| sig_lit(sig::STATUS + b, neg);
    Ok(match f {
        Filter::Type(t) => sig_lit(sig::TYPES + type_bit(*t), neg),
        Filter::Supertype(s) => sig_lit(sig::SUPER + supertype_bit(*s), neg),
        Filter::Colour(c) => sig_lit(sig::COLOURS + colour_bit(*c), neg),
        Filter::Colourless => sig_lit(sig::COLOURS + 5, neg),
        Filter::Multicoloured => sig_lit(sig::COLOURS + 6, neg),
        Filter::Zone(z) => sig_lit(sig::ZONE + zone_code(*z), neg),
        Filter::Tapped => st(status::TAPPED),
        Filter::Token => st(status::TOKEN),
        Filter::Attacking => st(status::ATTACKING),
        Filter::Blocking => st(status::BLOCKING),
        // CR 508.1b: the seat the attacker's combat-table row names, which the
        // candidate carries (`Candidate::defender`).
        Filter::AttackingPlayer(r) => {
            let code = match r {
                Relation::You => defender::YOU,
                Relation::Opponent => defender::OTHER,
                // A target player's seat is not a code the atom has.
                Relation::TargetPlayer(_) | Relation::DefendingPlayerOfSource => {
                    return Err("engine:attacking player relation".into());
                }
            };
            Lit::Atom(
                atom::ATTACKING_SEAT,
                if neg { cmp::NE } else { cmp::EQ },
                i16::from(code),
            )
        }
        // Seam M1-IR2 (M1L-25): built by that lane.
        Filter::Counters { .. } => return Err("engine:counter filter not built".into()),
        Filter::DealtDamageToControllerBySource => Lit::Atom(
            atom::DEALT_TO_CONTROLLER,
            [cmp::EQ, cmp::NE][usize::from(neg)],
            1,
        ),
        // CR 607.2a: built by CORE-2 (`routine::linked::exiled_with`).
        Filter::ExiledWith { link } => crate::routine::linked::exiled_with(*link)?,
        // CR 508.7a, 506.4: the creature was declared against the controller.
        Filter::AttackedControllerThisCombat => relation::attacked_you(neg),
        // CR 712.6, 701.27: the slot's TRANSFORMED bit.
        Filter::Transformed => st(status::TRANSFORMED),
        Filter::Card => st(status::CARD),
        Filter::Permanent => st(status::PERMANENT),
        Filter::Spell => st(status::SPELL),
        // CR 903.3, 903.3d: the slot's commander marker, never a characteristic.
        Filter::Commander => Lit::Atom(atom::COMMANDER, if neg { cmp::NE } else { cmp::EQ }, 1),
        // CR 607.2, 614.1c: the source's own entry choice, read through the
        // filter context (`FilterCx::chosen_type`, `chosen_colour`).
        Filter::ChosenType => Lit::Atom(atom::CHOSEN_TYPE, if neg { cmp::NE } else { cmp::EQ }, 1),
        Filter::ChosenColour => {
            Lit::Atom(atom::CHOSEN_COLOUR, if neg { cmp::NE } else { cmp::EQ }, 1)
        }
        Filter::Keyword(k) => sig_lit(keyword_at(k.clone())?, neg),
        // CR 115.1: a relation to the player chosen as a target has no patch
        // yet, and `relation_patch` reads only "you" and "an opponent".
        Filter::Controller(Relation::TargetPlayer(_))
        | Filter::Owner(Relation::TargetPlayer(_)) => {
            return Err("engine:target player not built".into());
        }
        // CR 506.2: the controller is the defending player of the source, an
        // attacking creature; only a target spec's engine fills it.
        Filter::Controller(Relation::DefendingPlayerOfSource) => Lit::Atom(
            atom::DEFENDING_PLAYER,
            if neg { cmp::NE } else { cmp::EQ },
            1,
        ),
        // A player's possessions are never "the defending player's" by owner.
        Filter::Owner(Relation::DefendingPlayerOfSource) => {
            return Err("engine:defending player owner".into());
        }
        Filter::Controller(r) => Lit::Patch(relation_patch(*r, false, neg)),
        Filter::Owner(r) => Lit::Patch(relation_patch(*r, true, neg)),
        Filter::Compare(p, c, Value::Fixed(n)) => {
            let k = prop_atom(*p);
            let c = if neg { invert(*c) } else { *c };
            let v = i16::try_from(*n).map_err(|_| "compile:filter constant".to_owned())?;
            Lit::Atom(k, cmp_code(c), v)
        }
        // A right side that is not a constant: an operand the site reads
        // through the filter context ([`cmp::OPND0`], CR 107.3a, 601.2b).
        Filter::Compare(p, c, v) => {
            let c = if neg { invert(*c) } else { *c };
            let (flag, k) = operand::place(v, site, table, sx)?;
            Lit::Atom(prop_atom(*p), cmp_code(c) | flag, k)
        }
        // CR 205.3: a residual atom on the subtype's program id.
        Filter::Subtype(s) => {
            let id = i16::try_from(table.id(s)?).map_err(|_| "compile:subtype ids".to_owned())?;
            Lit::Atom(atom::SUBTYPE, if neg { cmp::NE } else { cmp::EQ }, id)
        }
        // "Another": the spell is on the stack, its target is not (115.5).
        Filter::SameObject(ObjRef::Source) if neg && site == Site::SpellTarget => Lit::True,
        // Elsewhere an atom on the source (CR 109.2, 115.1 family).
        Filter::SameObject(ObjRef::Source) => {
            Lit::Atom(atom::SOURCE, if neg { cmp::NE } else { cmp::EQ }, 1)
        }
        // CR 301.5, 303.4: the object the source is attached to now (no LKI fallback).
        Filter::SameObject(ObjRef::AttachedToSource) => {
            Lit::Atom(atom::ATTACHED, if neg { cmp::NE } else { cmp::EQ }, 1)
        }
        // CR 400.7: the card the source became, the same card across the move.
        Filter::SameObject(ObjRef::SourceCard) => {
            Lit::Atom(atom::SOURCE_CARD, if neg { cmp::NE } else { cmp::EQ }, 1)
        }
        Filter::SameObject(ObjRef::Target(i)) => relation::compile(*i, neg, site)?,
        Filter::SameObject(_) => return Err("engine:filter same object".into()),
        Filter::Any | Filter::AllOf(_) | Filter::AnyOf(_) | Filter::Not(_) => {
            return Err("compile:filter literal".into());
        }
    })
}

const MAX_WORK: usize = 32;

/// Card-type bitmask of a pure card-type disjunction (`Type` or nested `AnyOf`
/// of types), `None` if any branch names anything else.
fn type_mask(f: &Filter) -> Option<u16> {
    match f {
        Filter::Type(t) => Some(1u16 << type_bit(*t)),
        Filter::AnyOf(v) if !v.is_empty() => v
            .iter()
            .try_fold(0u16, |acc, x| type_mask(x).map(|m| acc | m)),
        _ => None,
    }
}

/// Peels one multi-type card-type disjunction out of `f` into a `Target.types`
/// bitmask (CR 115.1), returning `(types_mask, remainder)`. Single-type filters
/// stay in the filter so existing layouts are unchanged.
pub fn peel_types(f: &Filter) -> (u16, Filter) {
    if let Some(m) = type_mask(f).filter(|m| m.count_ones() > 1) {
        return (m, Filter::Any);
    }
    let Filter::AllOf(v) = f else {
        return (0, f.clone());
    };
    let best = v
        .iter()
        .enumerate()
        .filter_map(|(i, x)| type_mask(x).filter(|m| m.count_ones() > 1).map(|m| (i, m)))
        .max_by_key(|&(_, m)| m.count_ones());
    let Some((idx, mask)) = best else {
        return (0, f.clone());
    };
    let rest: Vec<Filter> = v
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != idx)
        .map(|(_, x)| x.clone())
        .collect();
    let rem = match rest.len() {
        0 => Filter::Any,
        1 => rest.into_iter().next().unwrap_or(Filter::Any),
        _ => Filter::AllOf(rest),
    };
    (mask, rem)
}

/// The six permanent card types (CR 110.4a).
const PERM_TYPES: u16 = (1 << type_bit(CardType::Artifact))
    | (1 << type_bit(CardType::Battle))
    | (1 << type_bit(CardType::Creature))
    | (1 << type_bit(CardType::Enchantment))
    | (1 << type_bit(CardType::Land))
    | (1 << type_bit(CardType::Planeswalker));

/// Whether `v` (an `AnyOf` list) contains all six permanent card types
/// (CR 110.4a), returning the remaining extra branches so the six types can
/// fold to one [`atom::TYPE_ANY`] check over [`PERM_TYPES`].
fn six_permanent_types(v: &[Filter]) -> Option<Vec<Filter>> {
    let mut seen = 0u16;
    let mut other = Vec::new();
    for x in v {
        if let Filter::Type(t) = *x
            && (1u16 << type_bit(t)) & PERM_TYPES != 0
        {
            seen |= 1u16 << type_bit(t);
        } else {
            other.push(x.clone());
        }
    }
    (seen == PERM_TYPES).then_some(other)
}

/// Whether `v` (an `AnyOf` list) contains all five colours W, U, B, R, G
/// (CR 105.2: equivalent to `!Colourless` alongside any extra branches).
fn five_colours(v: &[Filter]) -> Option<Vec<Filter>> {
    let mut seen = 0u8;
    let mut other = Vec::new();
    for x in v {
        if let Filter::Colour(c) = *x {
            seen |= 1u8 << (c as u8);
        } else {
            other.push(x.clone());
        }
    }
    if seen == 0x1f {
        other.push(Filter::Not(Box::new(Filter::Colourless)));
        Some(other)
    } else {
        None
    }
}

fn product(a: Dnf, b: Dnf) -> Result<Dnf, Refusal> {
    let mut out = Vec::new();
    for x in &a {
        for y in &b {
            let mut c = x.clone();
            c.extend_from_slice(y);
            if clause(&c)?.is_none() {
                continue;
            }
            out.push(c);
            if out.len() > MAX_WORK {
                return Err("compile:filter clauses".into());
            }
        }
    }
    Ok(out)
}

/// The literal for a set of `Subtype` arms: `EQ` any of them, `NE` none.
fn subtype_set(
    subs: &[Filter],
    neg: bool,
    st: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    let mut ids = Vec::new();
    for x in subs {
        if let Filter::Subtype(n) = x {
            ids.push(st.id(n)?);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.len() > pf::MAX_SUBS {
        return Err("compile:filter subtypes".into());
    }
    let mut all = sx.sets.borrow_mut();
    let at = all.iter().position(|s| *s == ids).unwrap_or_else(|| {
        all.push(ids);
        all.len() - 1
    });
    Ok(Lit::Atom(
        atom::SUBTYPE_IN,
        if neg { cmp::NE } else { cmp::EQ },
        at as i16,
    ))
}

fn dnf(f: &Filter, neg: bool, site: Site, st: &Subtypes, sx: &Scratch<'_>) -> Result<Dnf, Refusal> {
    let conj = |v: &[Filter]| -> Result<Dnf, Refusal> {
        let mut acc: Dnf = vec![Vec::new()];
        for x in v {
            acc = product(acc, dnf(x, neg, site, st, sx)?)?;
        }
        Ok(acc)
    };
    let disj = |v: &[Filter]| -> Result<Dnf, Refusal> {
        if !neg {
            let mut work = five_colours(v);
            let slice = work.as_deref().unwrap_or(v);
            let mut acc: Dnf = Vec::new();
            if let Some(other) = six_permanent_types(slice) {
                acc.push(vec![Lit::Atom(atom::TYPE_ANY, cmp::EQ, PERM_TYPES as i16)]);
                work = Some(other);
            }
            if let Some(folded) = work {
                for x in &folded {
                    acc.extend(dnf(x, false, site, st, sx)?);
                }
                return Ok(acc);
            }
        }
        let mut acc: Dnf = Vec::new();
        for x in v {
            acc.extend(dnf(x, neg, site, st, sx)?);
        }
        Ok(acc)
    };
    Ok(match f {
        Filter::Any if neg => Vec::new(),
        Filter::Any => vec![Vec::new()],
        Filter::Not(x) => dnf(x, !neg, site, st, sx)?,
        Filter::AllOf(v) if neg => disj(v)?,
        Filter::AllOf(v) => conj(v)?,
        // CR 205.3: two or more subtypes fold to one set atom; the rest stay arms.
        Filter::AnyOf(v) if v.iter().filter(|x| matches!(x, Filter::Subtype(_))).count() > 1 => {
            let (subs, rest): (Vec<_>, Vec<_>) = v
                .iter()
                .cloned()
                .partition(|x| matches!(x, Filter::Subtype(_)));
            let lit = vec![subtype_set(&subs, neg, st, sx)?];
            if neg {
                product(vec![lit], conj(&rest)?)?
            } else {
                let mut acc = vec![lit];
                acc.extend(disj(&rest)?);
                acc
            }
        }
        Filter::AnyOf(v) if neg => conj(v)?,
        Filter::AnyOf(v) => disj(v)?,
        other => vec![vec![literal(other, neg, site, st, sx)?]],
    })
}

/// Whether conjunction `a` subsumes `b` (every object matching `b` matches `a`).
fn subsumes(a: &Conj, b: &Conj) -> bool {
    let (ca, aa) = a;
    let (cb, ab) = b;
    (ca.patch == patch::NONE || ca.patch == cb.patch)
        && (ca.mask & !cb.mask) == 0
        && (cb.want & ca.mask) == ca.want
        && aa.iter().all(|x| ab.contains(x))
}

/// Simplifies DNF conjunctions by deduplicating atoms, merging 1-bit
/// complementary clauses and dropping subsumed clauses.
fn simplify(mut list: Vec<Conj>) -> Vec<Conj> {
    for (_, a) in &mut list {
        a.sort_unstable();
        a.dedup();
    }
    loop {
        let mut merged = false;
        'outer: for i in 0..list.len() {
            for j in i + 1..list.len() {
                if list[i].0.patch == list[j].0.patch
                    && list[i].0.mask == list[j].0.mask
                    && list[i].1 == list[j].1
                {
                    let diff = list[i].0.want ^ list[j].0.want;
                    if diff.count_ones() == 1 {
                        list[i].0.mask &= !diff;
                        list[i].0.want &= !diff;
                        list.remove(j);
                        merged = true;
                        break 'outer;
                    }
                }
            }
        }
        if !merged {
            break;
        }
    }
    let mut keep: Vec<Conj> = Vec::with_capacity(list.len());
    for c in list {
        if keep.iter().any(|k| subsumes(k, &c)) {
            continue;
        }
        keep.retain(|k| !subsumes(&c, k));
        keep.push(c);
    }
    keep
}

/// The patch holding both `p` and `q`, `None` when a controller (or an owner)
/// half of one contradicts the other's.
fn merge_patch(p: u8, q: u8) -> Option<u8> {
    let half = |has: fn(u8) -> bool, ne: fn(u8) -> bool| match (has(p), has(q)) {
        (true, true) if ne(p) != ne(q) => Err(()),
        (true, _) => Ok(Some(ne(p))),
        (_, true) => Ok(Some(ne(q))),
        _ => Ok(None),
    };
    let c = half(patch::has_ctrl, patch::ctrl_ne).ok()?;
    let o = half(patch::has_owner, patch::owner_ne).ok()?;
    Some(match (c, o) {
        (Some(false), None) => patch::CTRL_EQ,
        (Some(true), None) => patch::CTRL_NE,
        (None, Some(false)) => patch::OWNER_EQ,
        (None, Some(true)) => patch::OWNER_NE,
        (Some(c), Some(o)) => patch::CTRL_EQ_OWNER_EQ + 2 * u8::from(c) + u8::from(o),
        (None, None) => patch::NONE,
    })
}

/// One conjunction as a clause and its atoms, None when contradictory.
fn clause(lits: &[Lit]) -> Result<Option<Conj>, Refusal> {
    let (mut mask, mut want, mut p) = (0u128, 0u128, patch::NONE);
    let mut atoms = Vec::new();
    for l in lits {
        match *l {
            Lit::Sig(m, w) => {
                if mask & m & (want ^ w) != 0 {
                    return Ok(None);
                }
                mask |= m;
                want |= w;
            }
            Lit::Patch(q) if p == patch::NONE || p == q => p = q,
            // CR 108.3, 109.4: a controller and an owner relation combine; two
            // of one kind that differ contradict.
            Lit::Patch(q) => match merge_patch(p, q) {
                Some(both) => p = both,
                None => return Ok(None),
            },
            Lit::Atom(k, c, v) => atoms.push((k, c, v)),
            Lit::True => {}
        }
    }
    // A one-hot field holds one bit: two wanted zones contradict.
    if (want >> sig::ZONE & 0xff).count_ones() > 1 {
        return Ok(None);
    }
    // A TYPE_ANY atom contradicts when the clause forces every bit in its mask to 0.
    let (tmask, twant) = ((mask >> sig::TYPES) as u16, (want >> sig::TYPES) as u16);
    for &(k, c, v) in &atoms {
        if k == atom::TYPE_ANY && c == cmp::EQ {
            let m = v as u16;
            if m == 0 || (tmask & m == m && twant & m == 0) {
                return Ok(None);
            }
        }
    }
    Ok(Some((
        Clause {
            mask,
            want,
            patch: p,
        },
        atoms,
    )))
}

/// Compiles one filter for `site`, numbering subtypes in `st`, at a site
/// whose engine fills nothing beyond the object: a compare against a value
/// that is not a constant refuses (`engine:filter number`), and so does a
/// relation to an earlier target (`engine:filter same object`).
pub fn compile(f: &Filter, site: Site, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    compile_with(f, site, st, 0)
}

/// [`compile`] for a routine's filter operand, which reads `ctx.x` (a search,
/// a choice, a test; CR 107.3a, 601.2b) and what else [`fills::ROUTINE`] names.
pub fn compile_x(f: &Filter, site: Site, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    compile_with(f, site, st, fills::ROUTINE)
}

/// [`compile`] at a site whose engine fills the [`needs`] bits `fills` (one
/// of the [`fills`] constants): a filter that reads anything else refuses.
pub fn compile_with(
    f: &Filter,
    site: Site,
    st: &Subtypes,
    fills: u16,
) -> Result<pf::Filter, Refusal> {
    compile_in(f, site, st, fills, &Scratch::default())
}

/// [`compile_with`] with `sx` holding what the caller computed beforehand
/// (a routine's registers, CR 608.2h).
pub(crate) fn compile_in(
    f: &Filter,
    site: Site,
    st: &Subtypes,
    fills: u16,
    sx: &Scratch<'_>,
) -> Result<pf::Filter, Refusal> {
    let pf = build(f, site, st, sx)?;
    let missing =
        pf.needs & (needs::X | needs::OPERANDS | needs::TARGETS | needs::DEFENDING) & !fills;
    if missing & needs::TARGETS != 0 {
        return Err("engine:filter same object".into());
    }
    // CR 506.2: only a target spec's engine fills the defending player.
    if missing & needs::DEFENDING != 0 {
        return Err("engine:defending player site".into());
    }
    if missing != 0 {
        return Err(operand::NUMBER.into());
    }
    Ok(pf)
}

/// [`compile_x`] at a routine site whose values `regs` (`(value, register)`
/// pairs) the routine computed before its op (CR 608.2h): a compare against
/// one reads its register.
pub fn compile_regs(
    f: &Filter,
    st: &Subtypes,
    regs: &[(Value, u8)],
) -> Result<pf::Filter, Refusal> {
    let sx = Scratch {
        regs,
        ..Scratch::default()
    };
    compile_in(f, Site::Routine, st, fills::ROUTINE, &sx)
}

fn build(f: &Filter, site: Site, st: &Subtypes, sx: &Scratch<'_>) -> Result<pf::Filter, Refusal> {
    let mut raw = Vec::new();
    for lits in dnf(f, false, site, st, sx)? {
        if let Some(conj) = clause(&lits)? {
            if conj.0.mask == 0 && conj.0.patch == patch::NONE && conj.1.is_empty() {
                return Ok(pf::Filter::ANY);
            }
            raw.push(conj);
        }
    }
    let simplified = simplify(raw);
    let mut out = pf::Filter::ANY;
    let mut atoms: Vec<Atom> = Vec::new();
    let mut n = 0usize;
    for (c, a) in simplified {
        if c.mask == 0 && c.patch == patch::NONE && a.is_empty() {
            return Ok(pf::Filter::ANY);
        }
        let slot = out
            .clauses
            .get_mut(n)
            .ok_or_else(|| "compile:filter clauses".to_owned())?;
        *slot = c;
        for (kind, cmp, mut value) in a {
            if kind == atom::SUBTYPE_IN {
                let ids = sx
                    .sets
                    .borrow()
                    .get(value as usize)
                    .cloned()
                    .unwrap_or_default();
                value = out
                    .push_subs(&ids)
                    .ok_or_else(|| "compile:filter subtypes".to_owned())?;
            }
            if let Some(x) = atoms
                .iter_mut()
                .find(|x| (x.kind, x.cmp, x.value) == (kind, cmp, value))
            {
                x.clauses |= 1 << n;
            } else {
                atoms.push(Atom {
                    kind,
                    cmp,
                    value,
                    clauses: 1 << n,
                });
            }
        }
        n += 1;
    }
    if n == 0 {
        return Err("compile:filter matches nothing".into());
    }
    if atoms.len() > MAX_ATOMS || n > MAX_CLAUSES {
        return Err("compile:filter atoms".into());
    }
    for (slot, a) in out.atoms.iter_mut().zip(&atoms) {
        *slot = *a;
    }
    // Operand 0 unstored is the announced X: a filter reads X or computed
    // values, never both (no card compares the two).
    let ops = sx.ops.borrow();
    if sx.x.get() && !ops.is_empty() {
        return Err(operand::NUMBER.into());
    }
    for (slot, o) in out.ops.iter_mut().zip(ops.iter()) {
        *slot = *o;
    }
    out.ops_n = ops.len() as u8;
    out.n = n as u8;
    out.atoms_n = atoms.len() as u8;
    Ok(out.with_reads())
}
