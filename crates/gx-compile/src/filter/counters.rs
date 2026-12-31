//! `gx-compile::filter::counters`: "has `cmp` N counters of a kind" (CR 122.1),
//! the [`atom::COUNTERS`] atom: `value` packs the counter-pool id in the low
//! byte ([`atom::ANY_COUNTER`] for every kind) and the threshold in the high
//! byte. The count is read from the object's counter cells, so only a site
//! whose engine reads it ([`AT_TARGET`], [`AT_ROUTINE`], [`AT_COST`], [`AT_SCOPE`]) may
//! carry the atom; anywhere else (a trigger's subject) it refuses
//! `engine:counter filter site` rather than test a count never read.

use gx_ir::effect::Counter;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{atom, atom::MAX_COUNTER_THRESHOLD, cmp, needs};

use super::{Lit, Refusal, Subtypes, cmp_code, invert};

/// The [`needs`] bit a target site fills for this atom: the engine counts the
/// candidate's counters at choice, at castability and on resolution.
pub(super) const AT_TARGET: u16 = needs::COUNTERS;
/// The [`needs`] bit a routine site fills for this atom: `FOR_EACH_OBJ`,
/// `COUNT`, a choice and a search count the candidate's counters.
pub(super) const AT_ROUTINE: u16 = needs::COUNTERS;

/// The [`needs`] bit a cost leg fills for this atom (CR 118.3, 601.2h): `gx-core::control::cast::costs` and
/// `activate::costs::pick` count the counters of what could be taken.
pub(super) const AT_COST: u16 = needs::COUNTERS;

/// The [`needs`] bit a static's program scope fills for this atom (FILT-14,
/// CR 611.3a, 122.1): `chars` counts the member's counters as the walk tests
/// it, and a slot whose counters moved is dirty in `COUNTERS`, a `chars`
/// slot input, so the walk reaches it again.
pub(super) const AT_SCOPE: u16 = needs::COUNTERS;

/// The [`needs`] bit a blocking restriction's blocker side fills for this atom
/// (CR 509.1b, 122.1): `gx-core::control::combat::checks` counts the blocker's
/// counters as blockers are declared.
pub(super) const AT_COMBAT: u16 = needs::COUNTERS;

/// The [`needs`] bit a state trigger's condition fills for this atom (CR 603.8,
/// 122.1): `gx-core::trigger::cond` counts the source's counters.
pub(super) const AT_STATE: u16 = needs::COUNTERS;

/// The [`needs`] bit a trigger's subject filter fills for this atom (CR 603.2,
/// 122.1): `gx-core::trigger` counts the subject's counters as the event is seen.
pub(super) const AT_TRIGGER: u16 = needs::COUNTERS;

/// The [`needs`] bit a condition's count fills for this atom (CR 603.4, 614.12,
/// 122.1): `gx-core::trigger::cond` counts the counters of each permanent it tests.
pub(super) const AT_COUNT: u16 = needs::COUNTERS;

/// The [`needs`] bit an activation condition on the ability's own source fills
/// for this atom (CR 602.5b, 122.1): `gx-core::control::activate::costs` counts
/// the source's counters as the ability is begun.
pub(super) const AT_ACTIVATION: u16 = needs::COUNTERS;

/// The refusal of a counters atom at a site that does not count them.
pub(super) const SITE: &str = "engine:counter filter site";
/// The refusal of a filter that counts two kinds of counter: one count serves
/// one kind.
pub(super) const KINDS: &str = "engine:counter filter kinds";
/// The refusal of a threshold that is not a constant in `0..=127`.
const THRESHOLD: &str = "compile:counter filter count";

/// The kind byte of a counters atom that counts `kind` (CR 122.1).
pub(crate) fn id(kind: Counter, st: &Subtypes) -> Result<u8, Refusal> {
    match kind {
        Counter::EachKind => Ok(atom::ANY_COUNTER),
        k => crate::routine::counter::of(k, st),
    }
}

/// The counters atom of `kind cmp value`; `neg` tests the opposite comparison
/// (an absent counter is a count of 0, so "not N or more" holds for it).
pub(super) fn compile(
    kind: Counter,
    c: Cmp,
    value: &Value,
    neg: bool,
    st: &Subtypes,
) -> Result<Lit, Refusal> {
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
        (n << 8) | i16::from(id(kind, st)?),
    ))
}

/// The counters atom that asks whether the object holds an odd (`odd`) or even number of counters
/// of every kind together (CR 122.1, 107.1): zero is even, and the comparison ignores the threshold.
pub(super) fn parity(odd: bool) -> Lit {
    // Wrong on purpose (test-only): odd and even change places.
    let odd = odd != crate::toggle::on("odd-and-even-swapped");
    let op = if odd { cmp::ODD } else { cmp::EVEN };
    Lit::Atom(atom::COUNTERS, op, i16::from(atom::ANY_COUNTER))
}
