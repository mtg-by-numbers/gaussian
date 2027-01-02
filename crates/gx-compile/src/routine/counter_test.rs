//! `gx-compile::routine::counter_test`: a `TEST` of "has a counter" on an
//! object that may have left (CR 122.1, 122.2, 608.2h).
//!
//! `TEST` reads the count off the object's slot, but a departed object has no
//! counters (CR 122.2) and the last-known information keeps no count, so "if
//! that creature had a counter" would read 0. The test compiles only for the
//! lone target of a body (an illegal lone target means the body does not
//! resolve, CR 608.2b) when no earlier op can have moved it, and for the
//! object the source is attached to, and for the ability's own source, which
//! reads its count by `COUNT_COUNTERS` (the live cells, or once it left the
//! counts its ability's last-known row holds, CR 608.2h, 122.2); every other
//! object refuses
//! `engine:counter test of a gone object`, never a wrong answer. The member of a trigger's
//! event group is counted the same way ([`of_event`]): the group holds the counts of one that left. An
//! attachment-state test (CR 700.9) follows the same rule and refuses
//! `engine:attachment state of a gone object`, but for the source of a trigger, whose
//! last-known row keeps the three answers ([`kept_as_worn`]); so does one of a kind of ability, for
//! the last-known row keeps that an effect gave abilities and not which.

use super::{Compiled, Refusal, Text};
use gx_ir::effect::Counter;
use gx_ir::filter::{Filter, KeywordFamily, ObjRef};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::{Opcode, spec::EventKind as K};

/// The refusal.
const GONE: &str = "engine:counter test of a gone object";
/// The refusal of an attachment-state test of an object that may have left (CR 608.2h).
const WORN_GONE: &str = "engine:attachment state of a gone object";

/// The refusal of a test of a kind of ability of an object that may have left (CR 608.2h).
const KIND_GONE: &str = "engine:kind of ability of a gone object";

/// The refusal of a test of the base size of an object that may have left (CR 608.2h).
const BASE_GONE: &str = "engine:base size of a gone object";

/// Whether `f` asks for a base power or toughness (CR 208.4b).
fn base_in_filter(f: &Filter) -> bool {
    match f {
        Filter::BaseSize(..) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(base_in_filter),
        Filter::Not(x) => base_in_filter(x),
        _ => false,
    }
}

/// Whether `f` names a count of counters anywhere in it.
pub(crate) fn in_filter(f: &Filter) -> bool {
    match f {
        Filter::Counters { .. } => true,
        // Wrong compile (scenario mutant): the parity of one that left is tested on it, and reads no.
        Filter::CounterParity(_) => !crate::toggle::on("gone-source-parity-reads-no"),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(in_filter),
        Filter::Not(x) => in_filter(x),
        _ => false,
    }
}

/// Whether `f` tests attachment state anywhere in it (CR 700.9): the chain of
/// attachments of a departed object is gone and its last-known row keeps none.
pub(crate) fn worn_in_filter(f: &Filter) -> bool {
    match f {
        Filter::Modified | Filter::Equipped | Filter::Enchanted | Filter::HasAttached(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(worn_in_filter),
        Filter::Not(x) => worn_in_filter(x),
        _ => false,
    }
}

/// Whether the last-known row of a permanent that left answers all that `f` asks of what was on it: whether it
/// was equipped, enchanted, modified, and none of what was attached (CR 608.2h, 700.9).
fn kept_as_worn(f: &Filter) -> bool {
    match f {
        Filter::HasAttached(_) => false,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().all(kept_as_worn),
        Filter::Not(x) => kept_as_worn(x),
        _ => !in_filter(f) && !kind_in_filter(f) && !base_in_filter(f),
    }
}

/// Whether `f` asks for a kind of ability an effect may have given (CR 113.10).
fn kind_in_filter(f: &Filter) -> bool {
    use KeywordFamily::{Activated, ActivatedNotMana, ManaAbility};
    match f {
        Filter::HasFamily(k) => matches!(k, Activated | ActivatedNotMana | ManaAbility),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(kind_in_filter),
        Filter::Not(x) => kind_in_filter(x),
        _ => false,
    }
}

/// Refuses a test of a member of the trigger's event group for a kind of ability an effect may
/// have given: a member that left is read from its last-known row (CR 608.2h, 603.10a).
pub(super) fn of_member(f: &Filter) -> Result<(), Refusal> {
    if kind_in_filter(f) {
        return Err(KIND_GONE.into());
    }
    if base_in_filter(f) {
        return Err(BASE_GONE.into());
    }
    Ok(())
}

/// Whether the op a routine line names can move an object between zones.
pub(super) fn moves(line: &str) -> bool {
    let name = line.split_whitespace().next().unwrap_or("");
    Opcode::from_name(name).is_some_and(|op| op.info().emits & K::ZoneMove.mask() != 0)
}

/// Refuses a `TEST` of filter `f` on `o` when `o` may have left its zone: a
/// target after a line that can move an object or beside another target, or
/// an object that is not a target nor the one the source is attached to, nor
/// a trigger's source asked what its row keeps ([`kept_as_worn`]).
/// `targets` is how many targets the enclosing body announces.
pub(super) fn guard(
    o: ObjRef,
    f: &Filter,
    lines: &[String],
    targets: usize,
) -> Result<(), Refusal> {
    let refused = if in_filter(f) {
        GONE
    } else if worn_in_filter(f) {
        WORN_GONE
    } else if kind_in_filter(f) {
        KIND_GONE
    } else if base_in_filter(f) {
        BASE_GONE
    } else {
        return Ok(());
    };
    let live = match o {
        ObjRef::Target(_) => targets == 1 && !lines.iter().any(|l| moves(l)),
        ObjRef::AttachedToSource => true,
        // CR 113.7a, 608.2h: the row is written as it leaves, for an ability that had triggered.
        ObjRef::Source => super::follow::source_live() && kept_as_worn(f),
        _ => false,
    };
    if live { Ok(()) } else { Err(refused.into()) }
}

/// The one counters atom of `f` and whether it is negated, when `f` is that
/// atom under any number of `Not`s and nothing else.
fn lone(f: &Filter, neg: bool) -> Option<(Counter, Cmp, i16, bool)> {
    match f {
        Filter::Counters {
            kind,
            cmp,
            value: Value::Fixed(n),
        } => Some((*kind, *cmp, i16::try_from(*n).ok()?, neg)),
        Filter::Not(x) => lone(x, !neg),
        _ => None,
    }
}

/// `TEST` of "has `cmp` N counters of a kind" on the ability's source
/// (CR 122.1, 608.2h): `COUNT_COUNTERS` then the comparison, so a source that
/// left is counted from its held row rather than tested as 0 (a gone object
/// fails every `TEST`, which would flip "has no counters"). `None` when `f`
/// is not that lone atom.
pub(super) fn source_read(
    o: ObjRef,
    f: &Filter,
    t: &mut Text<'_>,
) -> Result<Option<String>, Refusal> {
    if o != ObjRef::Source {
        return Ok(None);
    }
    let d = match (lone(f, false), parity(f)) {
        (Some(atom), _) => counted("ctx.self", atom, t)?,
        (_, Some(odd)) if in_filter(f) => halved("ctx.self", odd, t)?,
        _ => return Ok(None),
    };
    Ok(Some(format!("r{d}")))
}

/// Whether `f` asks for an odd (true) or even number of counters and nothing else, under any
/// number of `Not`s.
fn parity(f: &Filter) -> Option<bool> {
    match f {
        Filter::CounterParity(odd) => Some(*odd),
        Filter::Not(x) => parity(x).map(|odd| !odd),
        _ => None,
    }
}

/// The register that says whether the counters of every kind on `o` together are an odd (`odd`)
/// or an even number (CR 122.1, 107.1): `n - 2 * (n / 2)` of `COUNT_COUNTERS`, zero being even.
fn halved(o: &str, odd: bool, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let (d, h, k) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("COUNT_COUNTERS r{d}, {o}, #0"));
    t.lines.push(format!("LOAD r{k}, #2"));
    t.lines.push(format!("DIV r{h}, r{d}, r{k}"));
    t.lines.push(format!("MUL r{h}, r{h}, r{k}"));
    t.lines.push(format!("SUB r{d}, r{d}, r{h}"));
    if !odd {
        t.lines.push(format!("LOAD r{k}, #0"));
        t.lines.push(format!("EQ r{d}, r{d}, r{k}"));
    }
    Ok(d)
}

/// Whether [`of_event`] reads what `f` asks, for it asks about counters.
pub(super) fn apart(f: &Filter) -> bool {
    // Wrong compile (scenario mutant): one that left has no counters.
    in_filter(f) && !crate::toggle::on("gone-member-has-no-counters")
}

/// The register that says whether the member `m` of the trigger's event group passes `f` (CR 608.2h): what `f` asks
/// about counters is counted, for a member that left or phased out reads 0 in every `TEST`.
pub(super) fn of_event(
    m: &str,
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    if !in_filter(f) {
        let (test, d) = (super::filter_ref(c, f, t)?, t.reg()?);
        t.lines.push(format!("TEST r{d}, {test}, {m}"));
        return Ok(d);
    }
    if let Some(atom) = lone(f, false) {
        return counted(m, atom, t);
    }
    if let Some(odd) = parity(f) {
        return halved(m, odd, t);
    }
    let Filter::AllOf(all) = f else {
        return Err(GONE.into());
    };
    let mut every: Option<u8> = None;
    for f in all {
        let one = of_event(m, f, c, t)?;
        every = Some(match every {
            None => one,
            Some(d) => {
                t.lines.push(format!("MIN r{d}, r{d}, r{one}"));
                d
            }
        });
    }
    every.ok_or_else(|| GONE.into())
}

/// The register that says whether object `o` has as many counters as the atom asks for.
fn counted(
    o: &str,
    (kind, cmp, n, neg): (Counter, Cmp, i16, bool),
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    // CR 122.1: kind 0 of `COUNT_COUNTERS` is every kind.
    let kind = match kind {
        Counter::EachKind => 0,
        k => super::counter::of(k, t.st)?,
    };
    let cmp = if neg { crate::filter::invert(cmp) } else { cmp };
    let (d, k) = (t.reg()?, t.reg()?);
    t.lines.push(format!("COUNT_COUNTERS r{d}, {o}, #{kind}"));
    t.lines.push(format!("LOAD r{k}, #{n}"));
    let (name, x, y) = match cmp {
        Cmp::Lt => ("LT", d, k),
        Cmp::Le => ("LE", d, k),
        Cmp::Gt => ("LT", k, d),
        Cmp::Ge => ("LE", k, d),
        Cmp::Eq => ("EQ", d, k),
        Cmp::Ne => ("NE", d, k),
    };
    t.lines.push(format!("{name} r{d}, r{x}, r{y}"));
    Ok(d)
}
