//! `gx-compile::filter::relation`: "another target", the same object as an
//! earlier target of the spell or ability (CR 115.3), the
//! [`atom::TARGET_REF`](gx_prog::filter::atom::TARGET_REF) atom.
//!
//! Targets are announced in order (CR 601.2c, 602.2b, 603.3d), so a target's
//! filter can only name an earlier one, and the context holds four
//! ([`MAX_TARGET_REFS`]). Every other reference refuses
//! `engine:filter same object`: a later or the same target ([`forward_ref`]),
//! a fifth or later target, and a routine's filter, whose registers the engine
//! does not yet read back into the context.

use gx_ir::filter::{Filter, ObjRef};
use gx_prog::filter::{MAX_TARGET_REFS, atom, cmp, needs};

use super::{Lit, Refusal, Site};

/// The [`needs`] bits a target site fills for this relation: the engine reads
/// the earlier targets from the stack object at choice, at castability and on
/// resolution (CR 601.2c, 608.2b).
pub(super) const AT_TARGET: u16 = needs::TARGETS;
/// The [`needs`] bits a routine site fills for this relation: none, so a
/// routine's filter naming a target refuses.
pub(super) const AT_ROUTINE: u16 = 0;

/// "The same object as target `i`" (`neg`: "another"): the `TARGET_REF` atom.
pub(super) fn compile(i: u8, neg: bool, _site: Site) -> Result<Lit, Refusal> {
    if usize::from(i) >= MAX_TARGET_REFS {
        return Err("engine:filter same object".into());
    }
    let op = if neg { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(atom::TARGET_REF, op, i16::from(i)))
}

/// Whether `f` names target `k` or a later one: a target is chosen after only
/// the earlier ones (CR 601.2c), so the spec at index `k` may not read these.
pub(crate) fn forward_ref(f: &Filter, k: usize) -> bool {
    match f {
        Filter::SameObject(ObjRef::Target(i)) => usize::from(*i) >= k,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(|x| forward_ref(x, k)),
        Filter::Not(x) => forward_ref(x, k),
        _ => false,
    }
}

/// "Attacked you this combat" (CR 508.7a, 506.4): the
/// [`atom::ATTACKED_CONTROLLER_THIS_COMBAT`](gx_prog::filter::atom::ATTACKED_CONTROLLER_THIS_COMBAT)
/// membership atom, the creature's declared player against the filter's
/// "you"; `neg` tests it with `NE`.
pub(super) fn attacked_you(neg: bool) -> super::Lit {
    use gx_prog::filter::{atom, cmp};
    let c = if neg { cmp::NE } else { cmp::EQ };
    super::Lit::Atom(atom::ATTACKED_CONTROLLER_THIS_COMBAT, c, 1)
}
