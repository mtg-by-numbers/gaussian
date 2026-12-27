//! `gx-compile::filter::host`: [`Filter::AttachedToMatching`], the filter on
//! the permanent an attachment is attached to (CR 301.5, 303.4, 613), as one
//! [`atom::HOST`] literal over the host's fact bits.
//!
//! The gx-prog filter is flat atoms over one candidate, so the host's filter
//! must be a conjunction of host facts: card types, "you" or "an opponent"
//! controls, attacking. Anything else (a subtype, a colour, a disjunction)
//! refuses `engine:host filter`. An empty conjunction ("attached to a
//! permanent") tests that the host is a permanent of any controller (a player
//! can be a host, and the atom reads a permanent's characteristics).

use gx_ir::filter::{CardType, Filter, Relation};
use gx_prog::filter::{atom, cmp};

use super::{Lit, Refusal};

const REFUSAL: &str = "engine:host filter";

/// The host-fact mask of the host filter `f` (conjunctions only).
fn mask(f: &Filter) -> Result<u8, Refusal> {
    use atom::host as h;
    Ok(match f {
        Filter::Any | Filter::Permanent => 0,
        Filter::Type(CardType::Creature) => h::CREATURE,
        Filter::Type(CardType::Land) => h::LAND,
        Filter::Type(CardType::Artifact) => h::ARTIFACT,
        Filter::Type(CardType::Enchantment) => h::ENCHANTMENT,
        Filter::Type(CardType::Planeswalker) => h::PLANESWALKER,
        Filter::Attacking => h::ATTACKING,
        Filter::Controller(Relation::You) => h::YOU,
        Filter::Controller(Relation::Opponent) => h::OPPONENT,
        Filter::AllOf(xs) => {
            let mut m = 0;
            for x in xs {
                m |= mask(x)?;
            }
            m
        }
        _ => return Err(REFUSAL.into()),
    })
}

/// The attachment state of the candidate itself as an [`atom::WORN`] literal (CR 301.5, 303.4,
/// 700.9). The state is a mask, so of [`Filter::HasAttached`] only "an Aura you control"
/// (CR 109.5) has a bit; any other attached permanent refuses.
pub(super) fn worn(f: &Filter, neg: bool) -> Result<Lit, Refusal> {
    let aura = |s: &Filter| matches!(s, Filter::Subtype(x) if x == "Aura");
    let mask = match f {
        Filter::Modified => atom::worn::MODIFIED,
        Filter::Equipped => atom::worn::EQUIPPED,
        Filter::Enchanted => atom::worn::ENCHANTED,
        Filter::HasAttached(x) => match &**x {
            Filter::AllOf(v) if matches!(v.as_slice(), [a, Filter::Controller(Relation::You)] if aura(a)) => {
                atom::worn::YOUR_AURA
            }
            _ => return Err("engine:attached permanent filter".into()),
        },
        _ => return Err("compile:filter literal".into()),
    };
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    Ok(Lit::Atom(atom::WORN, op, i16::from(mask)))
}

/// Whether the wrong engine `name` is on: the host a routine reads is the
/// object itself, not the one it is attached to (a scenario mutant, CR 303.4,
/// 608.2h). The host read is the filter's relation, so its mutants live here.
pub(crate) fn reads_the_object_itself(name: &'static str) -> bool {
    crate::toggle::on(name)
}

/// Compiles `AttachedToMatching(f)` (`neg`: the complement, "not attached to
/// such a permanent").
pub(super) fn attached_to_matching(f: &Filter, neg: bool) -> Result<Lit, Refusal> {
    let mut m = mask(f)?;
    // "A permanent": any host that is one, whoever controls it.
    if m == 0 {
        m = atom::host::CONTROL;
    }
    // The attached-to filter mutant of `statics` breaks this read the same way.
    let neg = neg ^ crate::toggle::on("attached-to-filter-inverted");
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    // Wrong, on purpose, for the scenario mutants: no host test at all, or
    // the attacking bit dropped.
    if crate::toggle::on("host-filter-ignored") {
        return Ok(Lit::Atom(atom::ATTACHED_ANY, op, 1));
    }
    if crate::toggle::on("host-attacking-ignored") {
        m &= !atom::host::ATTACKING;
    }
    Ok(Lit::Atom(atom::HOST, op, i16::from(m)))
}
