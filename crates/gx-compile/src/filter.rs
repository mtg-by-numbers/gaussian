//! `gx-compile::filter`: filter to signature clauses + residual; read-sets.
//!
//! An IR [`Filter`] is pushed to negation normal form and expanded to its
//! disjunctive form (02 "Filter compile"). Each conjunction becomes one
//! [`Clause`]: type, supertype, colour, zone, status and keyword literals
//! set `mask` and `want` bits; "you control", "an opponent controls" and
//! their owner forms become the clause's context patch; power, toughness
//! and mana value comparisons become residual [`Atom`]s. A contradictory
//! conjunction is dropped. Literals the engine cannot test yet refuse the
//! filter with an `engine:` kind (a number that is not a constant), and
//! more than four clauses refuse with `compile:filter clauses`. A subtype
//! becomes a residual atom on its program id ([`Subtypes`], CR 205.3), and
//! "another" outside a spell's target an atom on the source (CR 109.2).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::filter::{CardType, Colour, Filter, ObjRef, Prop, Relation, Supertype, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{
    self as pf, Atom, Clause, MAX_ATOMS, MAX_CLAUSES, atom, cmp, patch, sig, status,
};

use crate::layout::keyword_bit;

/// A compile refusal: an `engine:` or `compile:` kind name.
pub type Refusal = String;

/// The program's subtype ids (CR 205.3): the card data's own vocabulary,
/// numbered from 1 in the order the program's cards first name them, so
/// faces and filters compiled with one table agree (02 "Subtypes in faces
/// and filters"). The store never holds a name.
#[derive(Debug, Default)]
pub struct Subtypes {
    ids: std::cell::RefCell<std::collections::BTreeMap<String, u16>>,
}

impl Subtypes {
    /// The id of subtype `name`, given a new one on first use.
    pub fn id(&self, name: &str) -> Result<u16, Refusal> {
        let mut ids = self.ids.borrow_mut();
        if let Some(&i) = ids.get(name) {
            return Ok(i);
        }
        // Atom values are i16: ids stay below 2^15.
        let i = u16::try_from(ids.len() + 1)
            .ok()
            .filter(|&i| i < 0x8000)
            .ok_or_else(|| "compile:subtype ids".to_owned())?;
        ids.insert(name.to_owned(), i);
        Ok(i)
    }

    /// Ids given so far.
    pub fn len(&self) -> usize {
        self.ids.borrow().len()
    }

    /// Whether no id was given.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Where a filter is tested: what "this object" can be there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Site {
    /// A spell's target: the source is on the stack, so "another" holds
    /// for any object outside the stack (CR 115.5).
    SpellTarget,
    /// Anywhere else.
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lit {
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

fn literal(f: &Filter, neg: bool, site: Site, table: &Subtypes) -> Result<Lit, Refusal> {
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
        Filter::Card => st(status::CARD),
        Filter::Permanent => st(status::PERMANENT),
        Filter::Keyword(k) => sig_lit(keyword_at(*k)?, neg),
        Filter::Controller(r) => Lit::Patch(relation_patch(*r, false, neg)),
        Filter::Owner(r) => Lit::Patch(relation_patch(*r, true, neg)),
        Filter::Compare(p, c, Value::Fixed(n)) => {
            let k = match p {
                Prop::Power => atom::POWER,
                Prop::Toughness => atom::TOUGHNESS,
                Prop::ManaValue => atom::MANA_VALUE,
            };
            let c = if neg { invert(*c) } else { *c };
            let v = i16::try_from(*n).map_err(|_| "compile:filter constant".to_owned())?;
            Lit::Atom(k, cmp_code(c), v)
        }
        Filter::Compare(..) => return Err("engine:filter number".into()),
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
        Filter::SameObject(_) => return Err("engine:filter same object".into()),
        Filter::Any | Filter::AllOf(_) | Filter::AnyOf(_) | Filter::Not(_) => {
            return Err("compile:filter literal".into());
        }
    })
}

const MAX_WORK: usize = 16;

fn product(a: Dnf, b: Dnf) -> Result<Dnf, Refusal> {
    let mut out = Vec::new();
    for x in &a {
        for y in &b {
            let mut c = x.clone();
            c.extend_from_slice(y);
            out.push(c);
            if out.len() > MAX_WORK {
                return Err("compile:filter clauses".into());
            }
        }
    }
    Ok(out)
}

fn dnf(f: &Filter, neg: bool, site: Site, st: &Subtypes) -> Result<Dnf, Refusal> {
    let conj = |v: &[Filter]| -> Result<Dnf, Refusal> {
        let mut acc: Dnf = vec![Vec::new()];
        for x in v {
            acc = product(acc, dnf(x, neg, site, st)?)?;
        }
        Ok(acc)
    };
    let disj = |v: &[Filter]| -> Result<Dnf, Refusal> {
        let mut acc: Dnf = Vec::new();
        for x in v {
            acc.extend(dnf(x, neg, site, st)?);
        }
        Ok(acc)
    };
    Ok(match f {
        Filter::Any if neg => Vec::new(),
        Filter::Any => vec![Vec::new()],
        Filter::Not(x) => dnf(x, !neg, site, st)?,
        Filter::AllOf(v) if neg => disj(v)?,
        Filter::AllOf(v) => conj(v)?,
        Filter::AnyOf(v) if neg => conj(v)?,
        Filter::AnyOf(v) => disj(v)?,
        other => vec![vec![literal(other, neg, site, st)?]],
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
            Lit::Patch(q) => {
                let ctl = |x| matches!(x, patch::CTRL_EQ | patch::CTRL_NE);
                if ctl(p) == ctl(q) {
                    return Ok(None);
                }
                return Err("compile:filter patches".into());
            }
            Lit::Atom(k, c, v) => atoms.push((k, c, v)),
            Lit::True => {}
        }
    }
    // A one-hot field holds one bit: two wanted zones contradict.
    if (want >> sig::ZONE & 0xff).count_ones() > 1 {
        return Ok(None);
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

/// Compiles one filter for `site`, numbering subtypes in `st`.
pub fn compile(f: &Filter, site: Site, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    let mut out = pf::Filter::ANY;
    let mut atoms: Vec<Atom> = Vec::new();
    let mut n = 0usize;
    let mut always = false;
    for lits in dnf(f, false, site, st)? {
        let Some((c, a)) = clause(&lits)? else {
            continue;
        };
        if c.mask == 0 && c.patch == patch::NONE && a.is_empty() {
            always = true;
            break;
        }
        let slot = out
            .clauses
            .get_mut(n)
            .ok_or_else(|| "compile:filter clauses".to_owned())?;
        *slot = c;
        for (kind, cmp, value) in a {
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
    if always {
        return Ok(pf::Filter::ANY);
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
    out.n = n as u8;
    out.atoms_n = atoms.len() as u8;
    Ok(out.with_reads())
}
