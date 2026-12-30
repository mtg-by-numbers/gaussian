//! `gx-core::control::cast::candidates`: target candidates (CR 115.1,
//! 115.5, 601.2c), seats then slots, never the spell itself.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::needs;
use gx_prog::spell::Target;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::ViewId;

use super::super::{Ctx, GameStore, StepError, player_rules};
use super::SLOT_BASE;
use crate::control::activate::SLOT_WORDS;
use crate::exec::zone_code;

pub(crate) mod feasible;
pub(crate) mod total;
pub(crate) mod upto;
use crate::target;
pub(crate) use feasible::joint::listed;

/// The single shared zone `spec.zones` names, if it names only one shared zone.
fn single_shared_zone(zones: u8, layout: usize) -> Option<u8> {
    match target::widened(zones) & !Target::YOURS {
        z if z == 1 << zone_code::BATTLEFIELD => Some(zone::battlefield(layout)),
        z if z == 1 << zone_code::STACK => Some(zone::stack(layout)),
        z if z == 1 << zone_code::EXILE => Some(zone::exile(layout)),
        z if z == 1 << zone_code::COMMAND => Some(zone::command(layout)),
        _ => None,
    }
}

/// The slots in the zones `zones` names (a spec's zone mask), as a set: read
/// from the zones' own lists, so a search for targets costs the objects there
/// and not every card of the game (CR 115.1).
pub(super) fn named_slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    zones: u8,
    layout: usize,
) -> [u32; SLOT_WORDS] {
    let zones = target::widened(zones);
    let mut set = [0u32; SLOT_WORDS];
    let r = cx.g.regions();
    // The seats' zones come first, then the shared ones (`target::code_of`).
    for z in 0..=zone::command(layout) {
        if target::code_of(z, layout).is_none_or(|c| zones & (1 << c) == 0) {
            continue;
        }
        for &si in zone::segment(r.order, r.zones, r.index, z) {
            if let Some(w) = set.get_mut(usize::from(si) / 32) {
                *w |= 1 << (si % 32);
            }
        }
    }
    set
}

/// The members of a slot set, ascending.
pub(super) fn ascending(set: [u32; SLOT_WORDS]) -> impl Iterator<Item = u16> {
    let mut next = (0usize, set[0]);
    core::iter::from_fn(move || {
        while next.1 == 0 {
            next.0 += 1;
            next.1 = *set.get(next.0)?;
        }
        let b = next.1.trailing_zeros() as usize;
        next.1 &= next.1 - 1;
        Some((32 * next.0 + b) as u16)
    })
}

/// The object whose qualities a target's keywords ask for: the ability in stack slot `me`, or `source`
/// ([`resolve_source_pulled`]'s `q`).
fn ability_or<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    source: u32,
) -> u32 {
    let r = cx.g.regions();
    r.slots
        .get(usize::from(me))
        .filter(|s| me != u16::MAX && s.stack_source != 0)
        .map_or(source, |s| {
            ObjRef {
                slot: me,
                incarnation: s.incarnation,
            }
            .to_u32()
        })
}

/// Resolves `(source, colours, q)` once for target legality checks after
/// `ViewId::Chars` has been pulled: `source` is the spell's or ability's
/// source ObjRef (fed to `FilterCx.source` for "another" and attachment
/// atoms); when `me != u16::MAX` and slot `me` holds a stack ability
/// (`stack_source != 0`), `q` is `me`'s ObjRef and `colours` comes from
/// [`target::stack_colours_pulled`] (following the ability's source live or
/// via LKI, CR 702.11d, 702.16b, 113.7a); otherwise `q` is `source` and
/// `colours` comes from [`target::source_colours_pulled`].
pub(super) fn resolve_source_pulled<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    source: u32,
) -> (u32, u8, u32) {
    let me_slot = (me != u16::MAX)
        .then(|| {
            cx.g.regions()
                .slots
                .get(usize::from(me))
                .map(|s| (s.incarnation, s.stack_source))
        })
        .flatten();
    if let Some((inc, stack_source)) = me_slot
        && stack_source != 0
    {
        let q = ObjRef {
            slot: me,
            incarnation: inc,
        }
        .to_u32();
        // Engine point (CR 113.7, 707.10c): wrong, an ability on the stack is its own source.
        let itself = source == 0 && gx_state::mutant::on("new-target-reads-the-ability");
        let source = match source {
            0 if itself => q,
            0 => stack_source,
            s => s,
        };
        let colours = target::stack_colours_pulled(cx, q);
        return (source, colours, q);
    }
    let source = if source != 0 {
        source
    } else {
        me_slot.map_or(0, |(inc, _)| {
            ObjRef {
                slot: me,
                incarnation: inc,
            }
            .to_u32()
        })
    };
    let colours = match source {
        0 => 0,
        o => target::source_colours_pulled(cx, o),
    };
    (source, colours, source)
}

/// Whether the targeting object is the card in `me` judged as the spell it
/// will be (CR 601.2a, 601.2c): no other `source` is named, and `me` is not
/// yet on the stack.
pub(super) fn proposed_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
    source: u32,
) -> bool {
    let r = cx.g.regions();
    // Engine point `proposed-spell-is-a-card` (debug builds only, CR 702.16b):
    // wrong, a quality that names spells does not read the card to be cast.
    source == 0
        && r.slots
            .get(usize::from(me))
            .is_some_and(|s| s.stack_source == 0 && s.zone != zone::stack(r.n))
        && !gx_state::mutant::on("proposed-spell-is-a-card")
}

/// Candidate target codes for `spec` in ascending order (seats, then slots),
/// never the spell or ability itself in slot `me` (CR 115.5; `u16::MAX`
/// before it is on the stack), for one controlled by `by` whose source is
/// `source` (an `ObjRef`, 0 for the object in `me`): a filter's "another"
/// excludes the source too (CR 115.1 family), while protection (CR 702.16b)
/// and hexproof-from (CR 702.11d) read the stack object's qualities when
/// `me` holds an ability already on the stack.
#[inline]
pub fn candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    me: u16,
    by_source: (u8, u32),
    each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    candidates_with(cx, spec, me, by_source, None, each)
}

/// [`candidates`] with the earlier targets named: `chosen` (the `ObjRef`s the
/// context reads, [`gx_prog::filter::FilterCx::targets`]) replaces what the
/// stack object holds, for a castability search over targets not yet written
/// (CR 601.2c).
pub(crate) fn candidates_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    me: u16,
    (by, source): (u8, u32),
    chosen: Option<&[u32; gx_prog::filter::MAX_TARGET_REFS]>,
    mut each: impl FnMut(u32) -> bool,
) -> Result<(), StepError> {
    // `target::legal`'s seat test, with the live mask read once: a seat in
    // the game (CR 800.4a) when the spec takes players.
    if spec.players {
        let (n, live) = (cx.seats().min(8), cx.live_mask());
        // "Target opponent": all but the controller's seat (CR 102.2, 115.1c).
        let live = spec.seats(live, by);
        for s in 0..n as u32 {
            // CR 702.11c: an opponent's spell or ability can't target a seat
            // with hexproof.
            if live & (1 << s) == 0
                || player_rules::warded(cx, s as u8, by, |cx| ability_or(cx, me, source))?
                || !seat_has(cx, spec, me, (by, source), chosen, s as u8)?
            {
                continue;
            }
            if !each(s) {
                return Ok(());
            }
        }
    }
    // A player-only target names no zone: no slot can be legal (CR 115.1).
    if spec.zones == 0 {
        return Ok(());
    }
    let layout = cx.layout_seats();
    let mut resolved: Option<(u8, u32, gx_prog::filter::FilterCx, target::Quick)> = None;
    // Engine point (CR 115.7e): a changed target is judged against the set it
    // replaces, so an object that is a target now stays out of the list.
    let held = if me != u16::MAX && gx_state::mutant::on("retarget-judged-against-old-set") {
        let inc =
            cx.g.regions()
                .slots
                .get(usize::from(me))
                .map_or(0, |s| s.incarnation);
        super::targets::targets_of(
            cx.g,
            ObjRef {
                slot: me,
                incarnation: inc,
            },
            8,
        )
    } else {
        [gx_state::event::stack_word::UNCHOSEN; 8]
    };
    for si in ascending(named_slots(cx, spec.zones, layout)) {
        // CR 115.5: never the spell or ability itself (`mutant`: `SelfTargetOffered`).
        if si == me && !gx_state::mutant::on("self-target-offered") {
            continue;
        }
        let i = usize::from(si);
        let Some(inc) = cx.g.regions().slots.get(i).map(|s| s.incarnation) else {
            break;
        };
        let (colours, q, fx, quick) = match &resolved {
            Some((colours, q, fx, quick)) => (*colours, *q, fx, quick),
            None => {
                cx.pull(ViewId::Chars)?;
                let proposed = proposed_spell(cx, me, source);
                let (src, colours, q) = resolve_source_pulled(cx, me, source);
                let mut fx = crate::filter_cx::prepare(cx, &spec.filter, by, src, q)?;
                fx.proposed_spell = proposed;
                if let Some(t) = chosen {
                    crate::filter_cx::targets::set_targets(cx.g, &*cx.d, &spec.filter, &mut fx, t);
                    crate::filter_cx::targets::set_alike(cx, &spec.filter, &mut fx, false);
                }
                let quick = target::Quick::new(spec, by, &fx);
                let (colours, q, fx, quick) = resolved.insert((colours, q, fx, quick));
                (*colours, *q, &*fx, &*quick)
            }
        };
        let v = ObjRef {
            slot: si,
            incarnation: inc,
        }
        .to_u32();
        if !held.contains(&v)
            && !quick.rejects(cx, v, i)
            && target::legal_pulled_prepared(cx, spec, v, by, (colours, q), fx)?
            && !each(SLOT_BASE + u32::from(si))
        {
            return Ok(());
        }
    }
    Ok(())
}

/// The target value a chosen candidate code `a` names (CR 601.2c, 602.2b): a seat in the game or
/// the object now in the slot, never the spell or ability `me` itself (CR 115.5).
#[inline(always)]
pub(crate) fn answered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: u32,
    me: u16,
) -> Result<u32, StepError> {
    let Some(slot) = a.checked_sub(SLOT_BASE) else {
        return if a < cx.seats() as u32 {
            Ok(a)
        } else {
            Err(StepError::OutOfRange)
        };
    };
    let slots = cx.g.regions().slots;
    match slots.get(slot as usize) {
        Some(s) if slot != u32::from(me) => Ok(ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
        .to_u32()),
        _ => Err(StepError::OutOfRange),
    }
}

/// Whether `seat` has the quality `spec` asks of a player ([`target::quality`]).
#[inline]
fn seat_has<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    me: u16,
    (by, source): (u8, u32),
    chosen: Option<&[u32; gx_prog::filter::MAX_TARGET_REFS]>,
    seat: u8,
) -> Result<bool, StepError> {
    if !spec.asks_seat() {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let (source, _, q) = resolve_source_pulled(cx, me, source);
    target::quality::holds(cx, &spec.filter, seat, (by, source, q), chosen, false)
}

/// First legal target candidate code for `spec`, or `None` when no legal
/// candidate exists (CR 115.1, 115.5, 601.2c).
pub fn first_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    me: u16,
    (by, source): (u8, u32),
) -> Result<Option<u32>, StepError> {
    if spec.players {
        let n = cx.seats().min(8);
        let mask = ((1u16 << n) - 1) as u8;
        let mut live = spec.seats(cx.live_mask(), by) & mask;
        while live != 0 {
            let s = live.trailing_zeros();
            // CR 702.11c: an opponent's spell or ability can't target a seat
            // with hexproof.
            if !player_rules::warded(cx, s as u8, by, |cx| ability_or(cx, me, source))?
                && seat_has(cx, spec, me, (by, source), None, s as u8)?
            {
                return Ok(Some(s));
            }
            live &= live - 1;
        }
    }
    if spec.zones == 0 {
        return Ok(None);
    }
    // Callers only test existence (`is_some`/`is_none`), so a single shared
    // zone walks its zone segment directly instead of scanning all slots.
    let layout = cx.layout_seats();
    if let Some(want) = single_shared_zone(spec.zones, layout) {
        let len = {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, want).len()
        };
        if len == 0 {
            return Ok(None);
        }
        cx.pull(ViewId::Chars)?;
        let proposed = proposed_spell(cx, me, source);
        let (source, colours, q) = resolve_source_pulled(cx, me, source);
        let mut fx = crate::filter_cx::prepare(cx, &spec.filter, by, source, q)?;
        fx.proposed_spell = proposed;
        let quick = target::Quick::new(spec, by, &fx);
        for k in 0..len {
            let slot_inc = {
                let r = cx.g.regions();
                let seg = zone::segment(r.order, r.zones, r.index, want);
                seg.get(k)
                    .copied()
                    .and_then(|si| r.slots.get(usize::from(si)).map(|s| (si, s.incarnation)))
            };
            let Some((si, inc)) = slot_inc else {
                break;
            };
            if si == me {
                continue;
            }
            let v = ObjRef {
                slot: si,
                incarnation: inc,
            }
            .to_u32();
            // Most of a zone fails the type or filter test on its
            // signature alone: that answer is read first.
            if quick.rejects(cx, v, usize::from(si)) {
                continue;
            }
            if target::legal_pulled_prepared(cx, spec, v, by, (colours, q), &fx)? {
                return Ok(Some(SLOT_BASE + u32::from(si)));
            }
        }
        return Ok(None);
    }
    let mut found = None;
    candidates(cx, spec, me, (by, source), |c| {
        found = Some(c);
        false
    })?;
    Ok(found)
}

/// Whether `spell` (the card in `slot`, cast by `seat`) can have its
/// targets chosen: a legal candidate for each (CR 601.2c), and at least one
/// to divide per target (601.2d). The listing, and a cast during a
/// resolution, share it (no dead end).
pub(crate) fn targets_feasible<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    // Engine point `castable-targets-unchecked` (CR 601.2e, wrong): a proposed
    // spell with no legal target is judged legal.
    Ok(
        feasible_loop::<_, _, _, _, false, false>(cx, spell, slot, seat, 0)?
            || gx_state::mutant::on("castable-targets-unchecked"),
    )
}

/// [`targets_feasible`] skipping alt-branch targets in `skip` (CR 118.9, 702.96a, 702.148a).
#[cold]
#[inline(never)]
pub(crate) fn targets_skip<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
    skip: u8,
) -> Result<bool, StepError> {
    feasible_loop::<_, _, _, _, true, false>(cx, spell, slot, seat, skip)
}

/// [`targets_feasible`] for the spell with its gift promised, where that changes its targets (CR
/// 702.174a, 702.174m): a gift costs nothing, so the promise is tried when the targets of the spell
/// without it cannot be chosen (CR 601.2b, 601.2c).
#[inline]
fn targets_promised<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
    skip: u8,
) -> Result<bool, StepError> {
    if !spell.gift
        || !spell.targets.iter().any(|t| t.unkicked_only)
        || gx_state::mutant::on("gift-listed-as-declined")
    {
        return Ok(false);
    }
    promised_loop(cx, spell, slot, seat, skip)
}

#[cold]
#[inline(never)]
fn promised_loop<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
    skip: u8,
) -> Result<bool, StepError> {
    feasible_loop::<_, _, _, _, true, true>(cx, spell, slot, seat, skip)
}

#[inline(always)]
fn feasible_loop<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const S: bool,
    const K: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
    skip: u8,
) -> Result<bool, StepError> {
    // One test for the rare shapes (a divided or a modal spell, CR 601.2d,
    // 700.2a): the common spell runs the plain loop below.
    if spell.divide | u16::from(spell.modes) != 0 {
        return super::modes::feasible(cx, spell, slot, seat, (K, if S { skip } else { 0 }));
    }
    for (i, t) in spell.targets.iter().enumerate() {
        // 702.174m, 702.33g: a target of a promised gift or of a kick only after it (not yet
        // announced), one of a spell without them only without;
        // 702.96a, 702.148a: an alt-branch target skipped for the other branch.
        if feasible::joint::not_with(t, K) || (S && i < 8 && (skip >> i) & 1 != 0) {
            continue;
        }
        // A spec whose filter reads X or earlier targets is judged by the
        // castability hook (CR 601.2c, 115.3).
        let found = if t.filter.needs & (needs::X | needs::TARGETS) != 0 {
            feasible::spec(cx, spell, t, slot, seat)?
        } else {
            first_candidate(cx, t, slot, (seat, 0))?.is_some()
        };
        // CR 601.2c, 115.6: an "up to" target may be left unchosen.
        if !found
            && (!upto::optional(upto::mask(cx, (spell.targets, spell.routine), seat), i)
                || gx_state::mutant::on("zero-targets-not-allowed"))
        {
            return Ok(!K && targets_promised(cx, spell, slot, seat, skip)?);
        }
    }
    if spell.targets.len() > 1 {
        let up_to = cx.env.derive.prog.up_to_targets(spell.routine);
        if upto::has_required_distinct(up_to) {
            let skip_mask =
                feasible::joint::inactive_mask(spell.targets, K, if S { skip } else { 0 });
            let rg = 0..spell.targets.len().min(8);
            let at = (seat, 0);
            return Ok(feasible::joint::distinct_words(
                cx,
                spell.targets,
                rg,
                up_to,
                skip_mask,
                slot,
                at,
            )? || !K && targets_promised(cx, spell, slot, seat, skip)?);
        }
    }
    Ok(true)
}

/// Whether every target of `spell` is a player chosen by a filter that reads
/// neither X nor other targets, with no division and no modes (CR 601.2c):
/// then another copy of the card in the same listing has the answer the copy
/// before it had, since no candidate depends on the slot cast from. Any other
/// spell scans again ([`targets_feasible`]): an object candidate can be the
/// slot itself, and the filter reads the slot's own characteristics. Reads
/// the program alone.
#[inline]
pub(crate) fn seats_only(spell: &gx_prog::spell::Spell<'_>) -> bool {
    spell.divide | u16::from(spell.modes) == 0
        && spell
            .targets
            .iter()
            .all(|t| t.zones == 0 && t.filter.needs & (needs::X | needs::TARGETS) == 0)
}

/// Whether `spell`'s targets can be chosen at some X (CR 601.2b, 601.2c): as
/// [`targets_skip`] judges them at X = 0, or at an X that raises the spell's mana value
/// past a protection that forbids every target there (CR 202.3e, 702.16b).
pub(crate) fn feasible_at_some_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
    skip: u8,
) -> Result<bool, StepError> {
    let at_zero = if skip != 0 {
        targets_skip(cx, spell, slot, seat, skip)?
    } else {
        targets_feasible(cx, spell, slot, seat)?
    };
    Ok(at_zero || spell.x != 0 && feasible::x::raised(cx, spell, (slot, seat, 0), false)?)
}

/// [`targets_feasible`] for a listing that goes on to price the spell (CR
/// 601.2b, 601.2c, 601.2f, 734): on success `spell`'s generic cost is raised
/// by the least X that leaves every X-reading target a legal candidate, so
/// paying it is paying some X that completes the cast; false when no X does.
#[inline]
pub(crate) fn feasible_priced<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &mut gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
    skip: u8,
) -> Result<bool, StepError> {
    let skip = if CASTING { skip } else { 0 };
    if !feasible_at_some_x(cx, spell, slot, seat, skip)? {
        return Ok(false);
    }
    // A spell with no {X} announces X = 0 (CR 107.3), which the castability
    // hook already judged: only an {X} spell is priced, out of line.
    Ok(
        (spell.x == 0 && feasible::x::leg(cx.g, cx.env.derive.prog, slot).is_none())
            || priced_x::<_, _, _, _, false>(cx, spell, slot, seat)?,
    )
}

/// [`feasible_priced`] for branch `mode`: `0` printed, `1` alt, `2` kicked, with the card on the stack where that
/// can change the targets (CR 601.2a, 601.2c).
#[inline]
pub(crate) fn feasible_branch<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &mut gx_prog::spell::Spell<'_>,
    (slot, seat): (u16, u8),
    (card, face): (u16, u8),
    mode: u8,
) -> Result<bool, StepError> {
    let there = super::on_stack::moves_targets(cx, spell, (slot, seat))?;
    super::on_stack::judged(cx, there, (slot, seat, face), |cx| {
        branch_now(cx, spell, (slot, seat), (card, face), mode)
    })
}

/// [`feasible_branch`] with the card where it is.
#[inline]
fn branch_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &mut gx_prog::spell::Spell<'_>,
    (slot, seat): (u16, u8),
    (card, face): (u16, u8),
    mode: u8,
) -> Result<bool, StepError> {
    if mode == 2 {
        return Ok(
            (feasible_loop::<_, _, _, _, false, true>(cx, spell, slot, seat, 0)?
                || spell.x != 0 && feasible::x::raised(cx, spell, (slot, seat, 0), true)?)
                && ((spell.x == 0 && feasible::x::leg(cx.g, cx.env.derive.prog, slot).is_none())
                    || priced_x::<_, _, _, _, true>(cx, spell, slot, seat)?),
        );
    }
    let skip = if cx.env.has_casting && !spell.targets.is_empty() {
        super::origin::inactive_alt_mask_for(cx.env.derive.prog, card, face, mode == 1)
    } else {
        0
    };
    // CR 107.3a, 118.9: an alternative cost that holds X announces one, which its leg
    // bounds; the targets are judged at each X the leg allows.
    if mode == 1 && feasible::x::alt_moves(cx, spell, slot)? {
        return feasible::x::alt_some(cx, spell, (slot, seat));
    }
    if mode == 1 && feasible::x::alt_banned(cx, slot)? {
        return Ok(false);
    }
    // CR 107.3b, 118.9: at any other alternative cost X is 0, so no higher X finds a target.
    if mode == 1 && spell.x != 0 && feasible::x::moves(cx, spell, slot)? {
        return Ok(targets_skip(cx, spell, slot, seat, skip)?
            && (!feasible::x::of_modes(spell)
                || feasible::x::completable(cx, spell, (slot, seat, 0), (true, true))?));
    }
    feasible_priced::<_, _, _, _, true>(cx, spell, slot, seat, skip)
}

/// The {X} arm of [`feasible_priced`], out of line: only a spell with `{X}`
/// pays for it.
#[cold]
#[inline(never)]
fn priced_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const K: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &mut gx_prog::spell::Spell<'_>,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    if !feasible::x::needs(cx, spell, slot, false) {
        return Ok(true);
    }
    let Some(x) = feasible::x::first(cx, spell, (slot, seat, 0), (false, K))? else {
        return Ok(false);
    };
    // Wrong on purpose under a mutant: X is paid once for a rule and once for a target.
    let x = if gx_state::mutant::on("x-paid-for-each-bound") {
        x.saturating_mul(2)
    } else {
        x
    };
    if spell.x != 0
        && let Some(g) = spell.cost.get_mut(gx_prog::spell::GENERIC)
    {
        // CR 107.3a: X once per `{X}` symbol.
        *g = g.saturating_add(x.saturating_mul(spell.x.max(1)));
    }
    Ok(true)
}
