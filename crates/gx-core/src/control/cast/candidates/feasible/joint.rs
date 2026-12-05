//! Castability of a target spec that reads earlier targets of the same cast (CR 601.2c, 115.3).
//!
//! Targets are announced in order, so whether a candidate for spec `k` is legal
//! depends on what the earlier specs it names chose: "another target creature"
//! has a candidate only if some creature is distinct from some legal choice for
//! the first target. [`spec`] answers by searching those choices in ascending
//! order and stopping at the first assignment that leaves `k` a candidate: only
//! the specs `k` reads, directly or through another spec, are searched, and at
//! most [`MAX_TARGET_REFS`] earlier targets are readable, so the search is
//! bounded by the board and ends at once when the first pick works. A cast that
//! is already on the stack reads its choices from the stack object instead
//! ([`crate::filter_cx`]); this search is for the spell not yet cast, an
//! activated ability not yet activated and a trigger not yet put on the stack.
//!
//! [`listed`] keeps a choice from stranding a later target: a candidate for a
//! spec that a later "another target" reads is offered only if that later spec
//! still has a candidate once it is chosen (CR 601.2c: no dead end).

use gx_prog::filter::{Filter, MAX_TARGET_REFS, atom, needs};
use gx_prog::spell::{Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{candidates, candidates_with, first_candidate};
use crate::control::{Ctx, GameStore, StepError, cast};
use crate::exec::SEAT_LIMIT;
use crate::legal::operand::OBJECT_BASE;

/// Whether `t` has a legal candidate.
pub(super) fn spec<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    t: &Target,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    match spell.targets.iter().position(|x| core::ptr::eq(x, t)) {
        Some(k) => feasible(
            cx,
            spell.targets,
            k,
            (slot, (seat, 0)),
            (0, &mut [0; MAX_TARGET_REFS]),
        ),
        None => Ok(first_candidate(cx, t, slot, (seat, 0))?.is_some()),
    }
}

/// Whether every spec of `specs` has a legal candidate (CR 601.2c, 602.2b,
/// 603.3d), for the targets of an ability or trigger not yet on the stack:
/// a spec that reads an earlier target is judged by [`feasible`].
pub(crate) fn all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    me: u16,
    by_source: (u8, u32),
) -> Result<bool, StepError> {
    for (k, t) in specs.iter().enumerate() {
        let found = if t.filter.needs & needs::TARGETS != 0 {
            feasible(
                cx,
                specs,
                k,
                (me, by_source),
                (0, &mut [0; MAX_TARGET_REFS]),
            )?
        } else {
            first_candidate(cx, t, me, by_source)?.is_some()
        };
        if !found {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The specs a filter's `TARGET_REF` atoms name, as a bit set.
fn reads(f: &Filter) -> u8 {
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .filter(|a| a.kind == atom::TARGET_REF)
        .fold(0, |m, a| m | 1 << (a.value as u16 & 7))
}

/// Whether spec `k` of `specs` has a candidate for some choice of the earlier
/// specs it reads (CR 601.2c): the first assignment found ends the search. The
/// specs before `fixed` are already chosen, in `chosen`.
fn feasible<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    k: usize,
    (me, by_source): (u16, (u8, u32)),
    (fixed, chosen): (usize, &mut [u32; MAX_TARGET_REFS]),
) -> Result<bool, StepError> {
    // The specs `k` depends on, directly or through another spec (an earlier
    // spec's own reads), in announcement order, `k` last.
    let k = k.min(7);
    let mut need = 1u8 << k;
    for j in (0..=k).rev() {
        if need >> j & 1 != 0
            && let Some(t) = specs.get(j)
        {
            need |= reads(&t.filter) & ((1u8 << j) - 1);
        }
    }
    let mut order = [0u8; 8];
    let mut n = 0;
    for j in (fixed..=k).filter(|&j| j == k || need >> j & 1 != 0) {
        if let Some(e) = order.get_mut(n) {
            *e = j as u8;
            n += 1;
        }
    }
    search(
        cx,
        specs,
        order.get(..n).unwrap_or(&[]),
        (me, by_source),
        chosen,
    )
}

/// Offers each legal candidate of spec `i` of `specs` to `each`, ascending, as
/// [`candidates`] does, except that a candidate which would leave a later spec
/// reading it with none is left out (CR 601.2c): `lookahead` is false for a
/// modal spell, whose later specs may belong to a mode not chosen.
pub(crate) fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    (me, lookahead): (u16, bool),
    by_source: (u8, u32),
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    // CR 115.3: a divided spell's targets are one instance of the word
    // "target", so an earlier one is not offered again.
    let taken = if i > 0 && lookahead {
        divided_taken(cx, me, i.min(MAX_TARGET_REFS))
    } else {
        None
    };
    if let Some(taken) = taken {
        let again = |c: u32| {
            taken
                .iter()
                .take(i)
                .any(|&v| match c.checked_sub(OBJECT_BASE) {
                    Some(slot) => v >= SEAT_LIMIT && v & 0xffff == slot,
                    None => v == c,
                })
        };
        return listed_inner(cx, (specs, i), (me, lookahead), by_source, |c| {
            again(c) || each(c)
        });
    }
    listed_inner(cx, (specs, i), (me, lookahead), by_source, each)
}

/// The first `n` targets the divided spell in slot `me` has chosen (`None`
/// for anything else: an ability, a spell that does not divide).
#[inline(never)]
fn divided_taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    n: usize,
) -> Option<[u32; 8]> {
    let s = cx.g.regions().slots.get(usize::from(me)).copied()?;
    if zone::kind(s.zone, cx.layout_seats()) != zone::ZoneKind::Stack {
        return None;
    }
    if cx.env.derive.prog.spell(s.card, s.face)?.divide == 0 {
        return None;
    }
    if gx_state::mutant::on("divided-targets-may-repeat") {
        return None;
    }
    let o = ObjRef {
        slot: me,
        incarnation: s.incarnation,
    };
    Some(cast::targets_of(cx.g, o, n))
}

/// [`listed`] once the spec is known.
fn listed_inner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (specs, i): (&[Target], usize),
    (me, lookahead): (u16, bool),
    by_source: (u8, u32),
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    let Some(spec) = specs.get(i) else {
        return Ok(());
    };
    // The later specs that read this one, directly or through another.
    let mut dep = 1u8 << i.min(7);
    for (j, t) in specs.iter().enumerate().take(8).skip(i + 1) {
        if reads(&t.filter) & dep != 0 {
            dep |= 1 << j;
        }
    }
    if !lookahead || dep == 1 << i.min(7) || i >= MAX_TARGET_REFS {
        return candidates(cx, spec, me, by_source, each);
    }
    let mut chosen = stack_chosen(cx, me);
    let mut skip = 0;
    while let Some(c) = nth(cx, spec, me, by_source, &chosen, skip)? {
        skip += 1;
        let obj = object_of(cx, c);
        if let Some(e) = chosen.get_mut(i) {
            *e = obj;
        }
        let mut ok = true;
        for j in i + 1..specs.len().min(8) {
            if dep >> j & 1 != 0 && !feasible(cx, specs, j, (me, by_source), (i + 1, &mut chosen))?
            {
                ok = false;
                break;
            }
        }
        if let Some(e) = chosen.get_mut(i) {
            *e = 0;
        }
        if ok && !each(c) {
            break;
        }
    }
    Ok(())
}

/// The objects the stack object in slot `me` has chosen so far (0 for none,
/// a player or no stack object), as the filter context reads them.
fn stack_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
) -> [u32; MAX_TARGET_REFS] {
    let mut out = [0; MAX_TARGET_REFS];
    let Some(inc) =
        cx.g.regions()
            .slots
            .get(usize::from(me))
            .map(|s| s.incarnation)
    else {
        return out;
    };
    let o = ObjRef {
        slot: me,
        incarnation: inc,
    };
    for (to, v) in out
        .iter_mut()
        .zip(cast::targets_of(cx.g, o, MAX_TARGET_REFS))
    {
        if v >= SEAT_LIMIT {
            *to = v;
        }
    }
    out
}

/// Chooses, for the spec at `order[0]`, each candidate in turn (under `chosen`),
/// and asks whether the specs after it can then be satisfied; the last spec
/// needs only one candidate.
fn search<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    specs: &[Target],
    order: &[u8],
    (me, by_source): (u16, (u8, u32)),
    chosen: &mut [u32; MAX_TARGET_REFS],
) -> Result<bool, StepError> {
    let Some((&j, rest)) = order.split_first() else {
        return Ok(true);
    };
    let Some(t) = specs.get(usize::from(j)) else {
        return Ok(false);
    };
    let mut skip = 0usize;
    loop {
        let found = if skip == 0 && t.filter.needs & needs::TARGETS == 0 {
            first_candidate(cx, t, me, by_source)?
        } else {
            nth(cx, t, me, by_source, chosen, skip)?
        };
        let Some(c) = found else {
            return Ok(false);
        };
        if rest.is_empty() {
            return Ok(true);
        }
        if let Some(e) = chosen.get_mut(usize::from(j)) {
            *e = object_of(cx, c);
        }
        if search(cx, specs, rest, (me, by_source), chosen)? {
            return Ok(true);
        }
        skip += 1;
    }
}

/// The `skip`th legal candidate of `t` (ascending) when the earlier targets are
/// `chosen`.
fn nth<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Target,
    me: u16,
    by_source: (u8, u32),
    chosen: &[u32; MAX_TARGET_REFS],
    skip: usize,
) -> Result<Option<u32>, StepError> {
    let (mut seen, mut found) = (0usize, None);
    candidates_with(cx, t, me, by_source, Some(chosen), |c| {
        if seen == skip {
            found = Some(c);
            return false;
        }
        seen += 1;
        true
    })?;
    Ok(found)
}

/// The `ObjRef` a candidate code names, 0 for a player (the relation compares objects).
fn object_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    code: u32,
) -> u32 {
    let Some(slot) = code.checked_sub(OBJECT_BASE) else {
        return 0;
    };
    cx.g.regions().slots.get(slot as usize).map_or(0, |s| {
        ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
        .to_u32()
    })
}
