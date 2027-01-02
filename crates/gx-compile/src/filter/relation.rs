//! `gx-compile::filter::relation`: "another target", the same object as an
//! earlier target of the spell or ability (CR 115.3), the
//! [`atom::TARGET_REF`](gx_prog::filter::atom::TARGET_REF) atom.
//!
//! Targets are announced in order (CR 601.2c, 602.2b, 603.3d), so a target's
//! filter can only name an earlier one, and the context holds four
//! ([`MAX_TARGET_REFS`]). Every other reference refuses
//! `engine:filter same object`: a later or the same target ([`forward_ref`]),
//! and a fifth or later target. A routine's filter reads the targets of the
//! resolving object (CR 608.2b), so "a land other than target 0" compiles there.

use gx_ir::effect::Target;
use gx_ir::filter::{Filter, ObjRef, Relation, SetProp, SharedProp};
use gx_ir::value::Value;
use gx_prog::count::set_arg;
use gx_prog::filter::host_ref::{SHARES_SET, of, share, shares as shares_value};
use gx_prog::filter::operand::kind;
use gx_prog::filter::{Atom, MAX_OPERANDS, MAX_TARGET_REFS, Operand, atom, cmp, host_ref, needs};

use super::{Lit, Refusal, Scratch, Site, Subtypes};

/// The [`needs`] bits a target site fills for this relation: the engine reads
/// the earlier targets from the stack object at choice, at castability and on
/// resolution (CR 601.2c, 608.2b).
pub(super) const AT_TARGET: u16 = needs::TARGETS;
/// The [`needs`] bits a routine site fills for this relation: the engine reads
/// the resolving object's targets into the context (CR 608.2b, 115.3).
pub(super) const AT_ROUTINE: u16 = needs::TARGETS;

fn earlier(kind: u8, i: u8, neg: bool, refusal: &'static str) -> Result<Lit, Refusal> {
    if usize::from(i) >= MAX_TARGET_REFS {
        return Err(refusal.into());
    }
    let op = if neg { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(kind, op, i16::from(i)))
}

/// "The same object as target `i`" (`neg`: "another"): the `TARGET_REF` atom.
pub(super) fn compile(i: u8, neg: bool, _site: Site) -> Result<Lit, Refusal> {
    earlier(
        atom::TARGET_REF,
        i,
        neg,
        "engine:filter same object relation",
    )
}

/// "Attached to target `i`" (`neg`: "not attached to target `i`"): the
/// `ATTACHED_TO_TARGET` atom (CR 301.5, 303.4, 115.3, 608.2c).
pub(super) fn attached_to(i: u8, neg: bool) -> Result<Lit, Refusal> {
    earlier(
        atom::ATTACHED_TO_TARGET,
        i,
        neg,
        "engine:filter attached to target",
    )
}

/// "The host of target `i`" (`neg`: "other than the host"): the `TARGET_HOST` atom
/// (CR 301.5, 303.4, 608.2h). Wrong, on purpose, for the scenario mutant: any
/// object.
pub(super) fn host_of_target(i: u8, neg: bool) -> Result<Lit, Refusal> {
    if usize::from(i) < MAX_TARGET_REFS && crate::toggle::on("host-of-target-offered") {
        return Ok(Lit::True);
    }
    earlier(atom::TARGET_HOST, i, neg, "engine:filter host of target")
}

/// "Blocked by target `i`" (`neg`: "not blocked by target `i`"): the
/// `BLOCKED_BY_TARGET` atom (CR 509.1h, 509.2, 115.3, 608.2c).
pub(super) fn blocked_by(i: u8, neg: bool) -> Result<Lit, Refusal> {
    earlier(
        atom::BLOCKED_BY_TARGET,
        i,
        neg,
        "engine:filter blocked by target",
    )
}

/// "Blocking target `i`" (`neg`: "not blocking target `i`"): the `BLOCKING_TARGET`
/// atom (CR 509.1g, 115.3, 608.2c).
pub(super) fn blocking(i: u8, neg: bool) -> Result<Lit, Refusal> {
    earlier(
        atom::BLOCKING_TARGET,
        i,
        neg,
        "engine:filter blocking target",
    )
}

/// "Owned by target `i`", a player an earlier target chose (`neg`: "not owned
/// by"): the `OWNER_TARGET_PLAYER` atom (CR 108.3, 115.1, 115.3).
pub(super) fn owned_by_target(i: u8, neg: bool) -> Result<Lit, Refusal> {
    earlier(
        atom::OWNER_TARGET_PLAYER,
        i,
        neg,
        "engine:filter owner target",
    )
}

/// "Controlled by target `i`", a player an earlier target chose (`neg`: "not
/// controlled by"): the `CONTROLLER_TARGET_PLAYER` atom (CR 109.4, 115.1, 115.3).
pub(super) fn controlled_by_target(i: u8, neg: bool) -> Result<Lit, Refusal> {
    earlier(
        atom::CONTROLLER_TARGET_PLAYER,
        i,
        neg,
        "engine:filter controller target",
    )
}

/// "Controlled by the controller of target `i`" (`neg`: "not"), or by target `i` when it is
/// a player: the `CONTROLLER_TARGET_PLAYER` atom with its `OF_OBJECT` flag (CR 109.4, 115.4,
/// 608.2h).
pub(super) fn controlled_with_target(i: u8, neg: bool) -> Result<Lit, Refusal> {
    match controlled_by_target(i, neg)? {
        Lit::Atom(k, op, v) => Ok(Lit::Atom(k, op, v | atom::OF_OBJECT)),
        other => Ok(other),
    }
}

/// The object an instruction before this one chose, made or moved, which `f` compares with; two of
/// them are refused.
pub(crate) fn held(f: &Filter) -> Result<Option<ObjRef>, Refusal> {
    let one = |o: &ObjRef| match o {
        ObjRef::TargetBecame(_)
        | ObjRef::Manifested(_)
        | ObjRef::Exiled(_)
        | ObjRef::Returned(_)
        | ObjRef::Moved(_)
        | ObjRef::Picked(_)
        | ObjRef::Paid(_)
        | ObjRef::GrantingObject => Some(*o),
        _ => None,
    };
    match f {
        // CR 205.3m, 608.2c: no context holds a target's creature types, so its register is read.
        Filter::SharesWith(SharedProp::CreatureTypes, o @ ObjRef::Target(_)) => Ok(Some(*o)),
        Filter::SameObject(o) => Ok(one(o)),
        Filter::SharesNameWith(o) | Filter::SharesWith(_, o) => Ok(one(o)),
        Filter::Not(x) => held(x),
        Filter::AllOf(v) | Filter::AnyOf(v) => {
            let mut out = None;
            for o in v.iter().map(held).collect::<Result<Vec<_>, _>>()? {
                if out.is_some() && o.is_some() && out != o {
                    return Err("engine:filter shares with two objects".into());
                }
                out = out.or(o);
            }
            Ok(out)
        }
        _ => Ok(None),
    }
}

/// "Has `property` in common with `o`", the trigger's event object or the one the routine holds in
/// a register (`at`; CR 603.2, 608.2c, 608.2h); `None` for any other object.
fn in_common(property: u8, o: ObjRef, at: Option<(ObjRef, u8)>, site: Site) -> Option<Lit> {
    let with = match at {
        Some((held, r)) if held == o => of::REGISTER + r,
        _ if o == ObjRef::EventSubject => of::EVENT,
        _ if o == ObjRef::Source && property == share::COLOUR => of::SOURCE,
        _ => return None,
    };
    let value = shares_value(property, with);
    (site == Site::Routine).then_some(Lit::Atom(atom::HOST_REF, cmp::EQ, value))
}

/// The atom of a filter that asks for something in common with another object: one the routine holds
/// in a register among them ([`held`]).
pub(super) fn shares(
    f: &Filter,
    (neg, site): (bool, Site),
    st: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    if matches!(f, Filter::SharesWithSet(..) | Filter::SharesWithOther(..)) {
        return with_set(f, (neg, site), st, sx);
    }
    // The event object's creature types have a value of their own.
    let property = property_of(f).filter(|&p| p != (share::CREATURE_TYPE, ObjRef::EventSubject));
    let own_name = matches!(f, Filter::SharesNameWith(ObjRef::EventSubject));
    let lit = property.and_then(|(p, o)| in_common(p, o, sx.held, site));
    if let Some(Lit::Atom(k, c, v)) = lit {
        // A held register's sharing answers "does not share" for an empty register too: no object
        // shares a type with none (CR 608.2h).
        let held = sx.held.is_some_and(|(_, r)| {
            gx_prog::filter::host_ref::shared(v).is_some_and(|(_, of)| of == of::REGISTER + r)
        });
        if !own_name && (!neg || held) {
            return Ok(Lit::Atom(k, if neg { cmp::NE } else { c }, v));
        }
    }
    match f {
        Filter::SharesNameWith(o) => shares_name(*o, neg, site),
        Filter::SharesWith(p, o) => shares_with(*p, *o, neg, site),
        Filter::Alike { prop, first, none } => alike(*prop, *first, neg != *none, site),
        _ => Err("compile:filter literal".into()),
    }
}

/// "The same name as target `i`" (`SHARES_NAME`) or "the same name as this
/// object" (`SOURCE_NAME`; CR 201.2a, 201.5, 115.3, 608.2c). Only the positive
/// form compiles: the atom's NE is "not the same name", true for an object with
/// no name, while "a different name than" is false for one (CR 201.2c), so a
/// negated form refuses by name until a distinct atom says which is meant.
fn shares_name(o: ObjRef, neg: bool, site: Site) -> Result<Lit, Refusal> {
    match o {
        _ if neg => Err("engine:filter different name".into()),
        ObjRef::Target(i) if usize::from(i) < MAX_TARGET_REFS => {
            Ok(Lit::Atom(atom::SHARES_NAME, cmp::EQ, i16::from(i)))
        }
        ObjRef::Source => Ok(Lit::Atom(atom::SOURCE_NAME, cmp::EQ, 1)),
        // CR 201.2a, 603.2, 608.2h: the object the trigger's event is about.
        ObjRef::EventSubject if site == Site::Routine => Ok(Lit::Atom(
            atom::HOST_REF,
            cmp::EQ,
            host_ref::SHARES_EVENT_NAME,
        )),
        _ => Err("engine:filter shares name".into()),
    }
}

/// The property ([`share`]) `f` says an object has in common with one other, and that object.
pub(crate) fn property_of(f: &Filter) -> Option<(u8, ObjRef)> {
    let (p, o) = match f {
        Filter::SharesNameWith(o) => (share::NAME, o),
        Filter::SharesWith(SharedProp::Colours, o) => (share::COLOUR, o),
        Filter::SharesWith(SharedProp::CardTypes, o) => (share::CARD_TYPE, o),
        Filter::SharesWith(SharedProp::PermanentTypes, o) => (share::PERMANENT_TYPE, o),
        Filter::SharesWith(SharedProp::CreatureTypes, o) => (share::CREATURE_TYPE, o),
        _ => return None,
    };
    Some((p, *o))
}

/// "Shares a colour / a card type with target `i`" (`SHARES_COLOUR`,
/// `SHARES_TYPE`; CR 105.2, 205.2a, 115.3, 608.2c). Only the positive form
/// compiles: "does not share" must hold for a target that is gone, which the
/// atom's `NE` would not say apart from "shares nothing".
fn shares_with(p: SharedProp, o: ObjRef, neg: bool, site: Site) -> Result<Lit, Refusal> {
    let kind = match p {
        SharedProp::Colours => atom::SHARES_COLOUR,
        SharedProp::CardTypes | SharedProp::PermanentTypes => atom::SHARES_TYPE,
        // CR 205.3m, 608.2h: a creature type shared with the source's host, now or last known.
        SharedProp::CreatureTypes => {
            return match o {
                _ if neg => Err("engine:filter does not share".into()),
                ObjRef::AttachedToSourceLki if site == Site::Routine => Ok(Lit::Atom(
                    atom::HOST_REF,
                    cmp::EQ,
                    host_ref::SHARES_CREATURE_TYPE,
                )),
                // CR 205.3m, 603.2, 608.2h: the object the trigger's event is about.
                ObjRef::EventSubject if site == Site::Routine => Ok(Lit::Atom(
                    atom::HOST_REF,
                    cmp::EQ,
                    host_ref::SHARES_EVENT_CREATURE_TYPE,
                )),
                // CR 205.3m, 608.2h: the source itself, now or as it last existed.
                ObjRef::Source if matches!(site, Site::Routine | Site::TriggerSubject) => {
                    Ok(Lit::Atom(
                        atom::HOST_REF,
                        cmp::EQ,
                        host_ref::SHARES_SOURCE_CREATURE_TYPE,
                    ))
                }
                _ => Err("engine:filter shares with".into()),
            };
        }
    };
    let of = match p {
        SharedProp::PermanentTypes => atom::OF_PERMANENT_TYPE,
        _ => 0,
    };
    match o {
        _ if neg => Err("engine:filter does not share".into()),
        ObjRef::Target(i) if usize::from(i) < MAX_TARGET_REFS => {
            Ok(Lit::Atom(kind, cmp::EQ, i16::from(i) | of))
        }
        _ => Err("engine:filter shares with".into()),
    }
}

/// Whether each test in `f` of something shared with a set is a "doesn't", and `f` asks for all of
/// them: then to share with none of the sets is one question.
pub(super) fn joined(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) => v.iter().all(joined),
        Filter::Not(x)
            if matches!(**x, Filter::SharesWithSet(..) | Filter::SharesWithOther(..)) =>
        {
            true
        }
        f => !compares_sets(f),
    }
}

/// Whether some part of `f` compares the object with a set.
fn compares_sets(f: &Filter) -> bool {
    match f {
        Filter::SharesWithSet(..) | Filter::SharesWithOther(..) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(compares_sets),
        Filter::Not(x) => compares_sets(x),
        _ => false,
    }
}

/// `f`, "shares a property with an object of a set", or with another one than itself (CR 109.3): the
/// `SHARES_SET` atom, and the set as a [`kind::SET`] operand, a packed count or the link of the cards
/// exiled with the source. Read where the engine asks for each candidate: a
/// routine's own instructions and a target.
fn with_set(
    f: &Filter,
    (neg, site): (bool, Site),
    st: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    let (p, set, reg) = match f {
        Filter::SharesWithSet(p, set) => (p, set, 0),
        Filter::SharesWithOther(p, set) => (p, set, kind::OTHERS),
        _ => return Err("compile:filter literal".into()),
    };
    let asked = matches!(
        site,
        Site::Routine
            | Site::SpellTarget
            | Site::TriggerTarget
            | Site::AbilityTarget
            | Site::TriggerSubject
    );
    if !asked {
        return Err("engine:filter shares with a set".into());
    }
    let linked = (reg == 0)
        .then(|| crate::routine::linked::compared(set))
        .flatten();
    let word = match linked {
        // CR 607.2a: the cards exiled with the source, by their link.
        Some(link) => Some((set_arg(0, link), 0)),
        None => crate::count::packed(&Value::Count(set.clone()), st)
            .filter(|(a, _)| a & crate::count::COUNT_HAND == 0),
    };
    let (arg, ext) = word.ok_or("engine:filter shares with a set")?;
    let reg = linked.map_or(reg, |_| kind::LINKED);
    let prop = match p {
        SetProp::Name => share::NAME,
        SetProp::Colours => share::COLOUR,
        SetProp::CardTypes => share::CARD_TYPE,
        SetProp::CreatureTypes => share::CREATURE_TYPE,
        SetProp::LandTypes => share::LAND_TYPE,
    };
    let o = Operand {
        kind: kind::SET,
        prop,
        reg,
        arg,
        ext,
    };
    let mut ops = sx.ops.borrow_mut();
    // The atom's answer is of all the sets at once: right where the object must share with none of them.
    if !sx.joined.get() && ops.iter().any(|x| x.kind == kind::SET && *x != o) {
        return Err("engine:filter shares with two sets".into());
    }
    if !ops.contains(&o) {
        if ops.len() == MAX_OPERANDS {
            return Err(super::operand::NUMBER.into());
        }
        ops.push(o);
    }
    let op = if neg { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(atom::HOST_REF, op, SHARES_SET))
}

/// Refuses a set beside a test of what an object on the stack targets or comes from: the two answers
/// have one place, [`Candidate::worn`](gx_prog::filter::Candidate::worn).
pub(super) fn set_beside_stack(atoms: &[Atom], ops: &[Operand]) -> Result<(), Refusal> {
    let on_stack = atoms.iter().any(|a| a.kind == atom::STACK_FACT);
    if on_stack && ops.iter().any(|o| o.kind == kind::SET) {
        return Err("engine:filter shares with a set on the stack".into());
    }
    Ok(())
}

/// The two targets of one word have `p` in common, or none (`none`; CR 601.2c): the `ALIKE`
/// atom of the later one, over target `first`.
fn alike(p: SharedProp, first: u8, none: bool, site: Site) -> Result<Lit, Refusal> {
    let of = match p {
        SharedProp::CardTypes => 0,
        SharedProp::CreatureTypes => atom::OF_CREATURE_TYPE,
        SharedProp::Colours | SharedProp::PermanentTypes => {
            return Err("engine:filter targets alike".into());
        }
    };
    if site == Site::Routine || usize::from(first) >= MAX_TARGET_REFS {
        return Err("engine:filter targets alike".into());
    }
    let op = if none { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(atom::ALIKE, op, i16::from(first) | of))
}

/// Whether `f` names target `k` or a later one: a target is chosen after only
/// the earlier ones (CR 601.2c), so the spec at index `k` may not read these.
pub(crate) fn forward_ref(f: &Filter, k: usize) -> bool {
    match f {
        Filter::SameObject(ObjRef::Target(i) | ObjRef::HostOfTarget(i))
        | Filter::AttachedTo(ObjRef::Target(i))
        | Filter::BlockedBy(ObjRef::Target(i))
        | Filter::BlockingObject(ObjRef::Target(i))
        | Filter::SharesNameWith(ObjRef::Target(i))
        | Filter::SharesWith(_, ObjRef::Target(i))
        | Filter::Alike { first: i, .. } => usize::from(*i) >= k,
        Filter::Owner(Relation::TargetPlayer(i))
        | Filter::Controller(
            Relation::TargetPlayer(i) | Relation::ControllerOf(ObjRef::Target(i)),
        ) => usize::from(*i) >= k,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(|x| forward_ref(x, k)),
        Filter::Not(x) => forward_ref(x, k),
        _ => false,
    }
}

/// The target list with every forward exclusion moved to the later target, or
/// `None` when no filter holds one.
///
/// The release may write "another target" on the earlier word too: target `k`'s
/// filter holds `Not(SameObject(Target(j)))` with `j > k` (as a whole filter or
/// a conjunct of its top-level `AllOf`). Distinctness is symmetric (CR 115.3: one
/// object is not chosen for two instances of "target" when the text says
/// "other") and targets are chosen in order (CR 601.2c), so testing it once, at
/// the later choice, is the same rule: the conjunct leaves target `k` and
/// target `j` gains `Not(SameObject(Target(k)))` unless it holds it. Any other
/// forward reference stays for [`forward_ref`] to refuse.
pub(crate) fn move_forward_exclusions(ts: &[Target]) -> Option<Vec<Target>> {
    let mut out: Vec<Target> = ts.to_vec();
    let mut changed = false;
    for k in 0..out.len() {
        let mut parts = conjuncts(&out[k].filter);
        let mut moved = Vec::new();
        parts.retain(|p| match exclusion(p) {
            Some(j) if usize::from(j) > k && usize::from(j) < ts.len() => {
                moved.push(j);
                false
            }
            _ => true,
        });
        if moved.is_empty() {
            continue;
        }
        changed = true;
        out[k].filter = rejoin(parts);
        for j in moved {
            let later = &mut out[usize::from(j)];
            let mut held = conjuncts(&later.filter);
            let back = another(u8::try_from(k).ok()?);
            if !held.contains(&back) {
                held.push(back);
            }
            later.filter = rejoin(held);
        }
    }
    changed.then_some(out)
}

/// `Not(SameObject(Target(j)))`: "another than target `j`".
fn exclusion(f: &Filter) -> Option<u8> {
    match f {
        Filter::Not(x) => match &**x {
            Filter::SameObject(ObjRef::Target(j)) => Some(*j),
            _ => None,
        },
        _ => None,
    }
}

fn another(j: u8) -> Filter {
    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(j))))
}

/// The top-level conjuncts of `f` (the filter itself when it is no `AllOf`).
fn conjuncts(f: &Filter) -> Vec<Filter> {
    match f {
        Filter::AllOf(v) => v.clone(),
        other => vec![other.clone()],
    }
}

/// The conjunction of `parts`: `Any` for none, the filter itself for one.
fn rejoin(mut parts: Vec<Filter>) -> Filter {
    match parts.len() {
        0 => Filter::Any,
        1 => parts.swap_remove(0),
        _ => Filter::AllOf(parts),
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

/// The targets `ts` with each `WordPlace(k)` read as `SameObject(Target(k))`, and for each of
/// the first eight places a bit for each `k` it read so: a later place of one word "target" of
/// several places, not "another target" (CR 115.3, 707.10c; #6522). `None` when none holds one.
pub(crate) fn word_places(ts: &[Target]) -> (Option<Vec<Target>>, [u8; 8]) {
    let mut m = [0u8; 8];
    if !ts.iter().any(|t| marked(&t.filter)) {
        return (None, m);
    }
    let mut out = ts.to_vec();
    for (k, t) in out.iter_mut().enumerate() {
        let read = unmark(&mut t.filter);
        if let Some(b) = m.get_mut(k) {
            *b = read;
        }
    }
    (Some(out), m)
}

/// Body `b` with its targets' `WordPlace` read as [`word_places`] reads it; `None` when it
/// holds none, so a routine compiles the filters it always did.
pub(crate) fn unmarked_body(b: &gx_ir::effect::Body) -> Option<gx_ir::effect::Body> {
    let (ts, _) = word_places(&b.targets);
    ts.map(|targets| gx_ir::effect::Body {
        targets,
        ..b.clone()
    })
}

/// Flags each `TARGET_REF` atom of `f` compared `NE` whose earlier target is in `word` with
/// [`atom::WORD_PLACE`](gx_prog::filter::atom::WORD_PLACE): the places [`word_places`] read.
pub(crate) fn mark_word(f: &mut gx_prog::filter::Filter, word: u8) {
    use gx_prog::filter::{atom, cmp};
    for a in f.atoms.iter_mut().take(usize::from(f.atoms_n)) {
        if a.kind == atom::TARGET_REF
            && a.cmp == cmp::NE
            && a.earlier().is_some_and(|i| word >> (i & 7) & 1 != 0)
        {
            a.value |= atom::WORD_PLACE;
        }
    }
}

fn marked(f: &Filter) -> bool {
    match f {
        Filter::WordPlace(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(marked),
        Filter::Not(x) | Filter::AttachedToMatching(x) | Filter::HasTargetMatching(x) => marked(x),
        _ => false,
    }
}

/// Reads each `WordPlace(k)` in `f` as `SameObject(Target(k))`; a bit for each `k` below 8.
fn unmark(f: &mut Filter) -> u8 {
    match f {
        Filter::WordPlace(k) => {
            let k = *k;
            *f = Filter::SameObject(ObjRef::Target(k));
            1u8.checked_shl(u32::from(k)).unwrap_or(0)
        }
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter_mut().fold(0, |m, x| unmark(x) | m),
        Filter::Not(x) | Filter::AttachedToMatching(x) | Filter::HasTargetMatching(x) => unmark(x),
        _ => 0,
    }
}
