//! `gx-compile::filter::stack`: an ability on the stack in a filter (CR 113.1c, 113.3,
//! 113.7, 405.1).
//!
//! The sort of ability is two status bits of the object's signature, so any site may ask
//! for it. Its source is not a characteristic of the ability: a clause that asks for it
//! ([`of_source`]) is read on a second candidate, the source's own characteristics (last
//! known ones once it has left, CR 113.7a) under the ability's controller, zone and
//! status, which only a target's judge makes ([`SITE`] elsewhere).

use super::{Lit, Refusal};
use gx_ir::filter::StackAbility;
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
        (StackAbility::Activated, false) => {
            Ok(Lit::Sig(ability | activated, ability | activated))
        }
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
        Lit::Atom(atom::STACK_FACT, cmp::EQ, i16::from(atom::stack_fact::SOURCE)),
    ]
}
