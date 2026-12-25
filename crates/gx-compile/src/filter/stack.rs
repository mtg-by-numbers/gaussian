//! `gx-compile::filter::stack`: an ability on the stack in a filter (CR 113.1c, 113.3,
//! 113.7, 405.1).
//!
//! The sort of ability is two status bits of the object's signature, so any site may ask
//! for it. Its source is not a characteristic of the ability: a clause that asks for it
//! ([`of_source`]) is read on a second candidate, the source's own characteristics (last
//! known ones once it has left, CR 113.7a) under the ability's controller, zone and
//! status, which only a target's judge makes ([`SITE`] elsewhere).
//!
//! What a spell or ability targets (CR 115.9) is read the same way: the clauses that describe
//! a target carry [`stack_fact::TARGET`](atom::stack_fact::TARGET) and are tested on each of
//! its targets, and the clauses about the object itself ask for the answer
//! ([`fact`]; [`TARGETS_SITE`] where no judge looks).

use super::{Lit, Refusal};
use gx_ir::filter::{Filter, Relation, StackAbility};
use gx_prog::filter::{atom, cmp, sig, status};

/// The refusal of a read of an ability's source at a site that does not make it.
pub(crate) const SITE: &str = "engine:ability source site";

/// The status bit `b`.
const fn bit(b: u32) -> u128 {
    1 << (sig::STATUS + b)
}

/// "Is an ability on the stack" of the sort `a` (CR 113.3b, 113.3c); `neg`: is not. "Not a
/// triggered ability" holds for a spell as well, which one literal cannot say, so the
/// negation of one sort refuses by name; that of "an ability" is one bit.
pub(super) fn sort(a: StackAbility, neg: bool) -> Result<Lit, Refusal> {
    let (ability, activated) = (bit(status::ABILITY), bit(status::ACTIVATED));
    match (a, neg) {
        (StackAbility::Any, false) => Ok(Lit::Sig(ability, ability)),
        (StackAbility::Any, true) => Ok(Lit::Sig(ability, 0)),
        // Scoped wrong compile (CR 113.3): the word takes the other sort too.
        (_, false) if crate::toggle::on("ability-sort-unread") => Ok(Lit::Sig(ability, ability)),
        (StackAbility::Activated, false) => Ok(Lit::Sig(ability | activated, ability | activated)),
        (StackAbility::Triggered, false) => Ok(Lit::Sig(ability | activated, ability)),
        (_, true) => Err("engine:not one sort of ability filter".into()),
    }
}

/// The literals of a clause read on the source of an ability on the stack (CR 113.7).
pub(super) fn of_source() -> Vec<Lit> {
    // Scoped wrong compile (CR 113.7): the clause asks the ability for what its source is.
    if crate::toggle::on("ability-source-unread") {
        return vec![Lit::Sig(bit(status::ABILITY), bit(status::ABILITY))];
    }
    vec![
        Lit::Sig(bit(status::ABILITY), bit(status::ABILITY)),
        Lit::Atom(
            atom::STACK_FACT,
            cmp::EQ,
            i16::from(atom::stack_fact::SOURCE),
        ),
    ]
}

/// The refusal of a read of what a spell or ability targets at a site that does not
/// look at its targets.
pub(crate) const TARGETS_SITE: &str = "engine:filter spell targets site";

/// The literal of one [`stack_fact`](atom::stack_fact) mask; `neg`: none of its bits.
pub(super) const fn fact(bits: u8, neg: bool) -> Lit {
    let cmp = if neg { cmp::NE } else { cmp::EQ };
    Lit::Atom(atom::STACK_FACT, cmp, bits as i16)
}

/// The facts of "that targets [an object]" (CR 115.9b).
pub(super) fn matched() -> u8 {
    use atom::stack_fact::{AIMS_AT_MATCH, AIMS_AT_OTHER, AIMS_AT_YOU};
    // Rule-wide wrong compile (CR 115.9b): no object target matches.
    if crate::toggle::on("targets-any-as-only") {
        return 0;
    }
    // Scoped wrong compile (CR 115.9b): a player is a target like the object it names.
    if crate::toggle::on("spell-target-unread") {
        return AIMS_AT_MATCH | AIMS_AT_YOU | AIMS_AT_OTHER;
    }
    AIMS_AT_MATCH
}

/// The literal of "with a single target" (CR 115.9a).
pub(super) fn single(neg: bool) -> Lit {
    // Rule-wide wrong compile (CR 115.9a): every spell counts as one target.
    if crate::toggle::on("target-count-legal-only") {
        return fact(0, !neg);
    }
    fact(atom::stack_fact::SINGLE, neg)
}

/// The fact of "that targets only [an object]" (CR 115.9c).
pub(super) const fn only() -> u8 {
    atom::stack_fact::ONE_SAME
}

/// The facts of a player target in relation `r` to "you" (CR 115.9b, 109.5).
pub(super) fn player(r: Option<Relation>) -> Result<u8, Refusal> {
    use atom::stack_fact::{AIMS_AT_OTHER, AIMS_AT_YOU};
    match r {
        None => Ok(AIMS_AT_YOU | AIMS_AT_OTHER),
        Some(Relation::You) => Ok(AIMS_AT_YOU),
        Some(Relation::Opponent) => Ok(AIMS_AT_OTHER),
        Some(_) => Err(TARGETS_SITE.into()),
    }
}

/// The filter a target of the object has to match (CR 115.9b), the one inside a
/// [`Filter::HasTargetMatching`] of `f`; two different ones refuse, as one fact serves one.
pub(super) fn aimed(f: &Filter) -> Result<Option<&Filter>, Refusal> {
    match f {
        Filter::HasTargetMatching(x) => Ok(Some(x)),
        Filter::Not(x) => aimed(x),
        Filter::AllOf(v) | Filter::AnyOf(v) => {
            v.iter().try_fold(None, |a, x| match (a, aimed(x)?) {
                (Some(a), Some(b)) if a != b => Err("engine:two spell target filters".into()),
                (a, b) => Ok(a.or(b)),
            })
        }
        _ => Ok(None),
    }
}
