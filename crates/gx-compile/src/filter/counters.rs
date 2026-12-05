//! `gx-compile::filter::counters`: "has `cmp` N counters of a kind" (CR 122.1),
//! the [`atom::COUNTERS`] atom: `value` packs the counter-pool id in the low
//! byte ([`atom::ANY_COUNTER`] for every kind) and the threshold in the high
//! byte. The count is read from the object's counter cells, so only a site
//! whose engine reads it ([`AT_TARGET`], [`AT_ROUTINE`]) may carry the atom;
//! anywhere else (a trigger's subject, a static's scope, a cost) it refuses
//! `engine:counter filter site` rather than test a count never read.

use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{atom, atom::MAX_COUNTER_THRESHOLD, needs};

use super::{Lit, Refusal, cmp_code, invert};

/// The [`needs`] bit a target site fills for this atom: the engine counts the
/// candidate's counters at choice, at castability and on resolution.
pub(super) const AT_TARGET: u16 = needs::COUNTERS;
/// The [`needs`] bit a routine site fills for this atom: `FOR_EACH_OBJ`,
/// `COUNT`, a choice and a search count the candidate's counters.
pub(super) const AT_ROUTINE: u16 = needs::COUNTERS;

/// The refusal of a counters atom at a site that does not count them.
pub(super) const SITE: &str = "engine:counter filter site";
/// The refusal of a filter that counts two kinds of counter: one count serves
/// one kind.
pub(super) const KINDS: &str = "engine:counter filter kinds";
/// The refusal of a threshold that is not a constant in `0..=127`.
const THRESHOLD: &str = "compile:counter filter count";

/// The counters atom of `kind cmp value`; `neg` tests the opposite comparison
/// (an absent counter is a count of 0, so "not N or more" holds for it).
pub(super) fn compile(kind: u8, c: Cmp, value: &Value, neg: bool) -> Result<Lit, Refusal> {
    let Value::Fixed(n) = value else {
        return Err(THRESHOLD.into());
    };
    let n = i16::try_from(*n)
        .ok()
        .filter(|n| (0..=MAX_COUNTER_THRESHOLD).contains(n))
        .ok_or_else(|| THRESHOLD.to_owned())?;
    let c = if neg { invert(c) } else { c };
    Ok(Lit::Atom(
        atom::COUNTERS,
        cmp_code(c),
        (n << 8) | i16::from(kind),
    ))
}
