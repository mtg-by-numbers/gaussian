//! Castability of a target spec that reads the announced X (CR 107.3a, 601.2b,
//! 601.2c). X is announced before targets are chosen, so a cast is only
//! completable when some X leaves every X-reading target spec a legal target;
//! otherwise it would be reversed (CR 734). A spec's [`window`] is the set of X
//! (64 values at a time) at which some candidate passes the filter
//! ([`gx_prog::filter::x_mask_from`]), the specs AND together, and the
//! announcement offers only those X ([`XSet`]). The listing pays the least such
//! X ([`first`]): payable at it exactly when payable at some X in the set.
//!
//! X also raises the spell's own mana value (CR 202.3e), which protection from a mana
//! value reads (702.16a). When a permanent has such protection ([`moves`]) every X is
//! judged by itself with the mana value it gives ([`holds`]): a higher X may lose targets
//! or gain them, so nothing is concluded from one X for the next.
//!
//! A rule that forbids spells of some mana values bounds X the same way (601.3a;
//! [`ban::window`]): the X it leaves are ANDed with the others.

use gx_prog::spell::{Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::derive::ViewId;

use super::super::upto;
use super::joint;
use crate::control::cast::{ban, modes};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};
use crate::target;

/// The 64-value windows of X an `x_max` of a byte spans.
const WINDOWS: u16 = 4;

/// The battlefield as a target spec's zones.
const IN_PLAY: u8 = 1 << crate::exec::zone_code::BATTLEFIELD;

/// The X values an announcement may name, one bit each.
#[derive(Clone, Copy, Default)]
pub(in crate::control) struct XSet([u64; WINDOWS as usize]);

impl XSet {
    /// Keeps of window `w` (64 values of X) only the values in `m`.
    pub(in crate::control) fn and(&mut self, w: u16, m: u64) {
        if let Some(s) = self.0.get_mut(usize::from(w)) {
            *s &= m;
        }
    }

    /// Whether X = `x` is in the set.
    pub(in crate::control) fn has(&self, x: u32) -> bool {
        self.0
            .get(x as usize / 64)
            .is_some_and(|w| w >> (x % 64) & 1 != 0)
    }
}

/// Whether `spell` has a required target spec whose filter reads X (CR 107.3a,
/// 115.6, 601.2c): optional ("up to N") specs may take zero targets and never
/// constrain X.
pub(in crate::control) fn reads(prog: &dyn Program, spell: &Spell<'_>) -> bool {
    // CR 601.2c, 107.3a: "X target": X is bounded by the legal candidates.
    if prog.target_counts(spell.routine) >> 8 != 0 {
        return true;
    }
    let up_to = prog.up_to_targets(spell.routine);
    spell
        .targets
        .iter()
        .enumerate()
        .any(|(i, t)| !t.gift_only && !upto::optional(up_to, i) && t.filter.reads_x())
}

/// Whether a mode of `spell` has a target whose filter reads X (CR 700.2a, 601.2b): the modes and X
/// are judged together then, as they are where the targets move with X ([`moves`]).
pub(in crate::control::cast) fn of_modes(spell: &Spell<'_>) -> bool {
    spell.modes != 0 && spell.targets.iter().any(|t| t.filter.reads_x())
}

/// The required additional cost's leg of the spell in `slot` when its filter
/// compares with the announced X (CR 107.3a, 601.2b): the caster announces an X
/// only an object that passes the leg may name.
pub(in crate::control) fn leg<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
) -> Option<gx_prog::spell::Leg> {
    crate::control::cast::required_cost::of_slot(g, prog, slot, 0).filter(|l| l.filter.reads_x())
}

/// The alternative cost's leg of the spell in `slot` when its filter compares
/// with the announced X (CR 107.3a, 118.9, 601.2b).
pub(in crate::control) fn alt_leg<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
) -> Option<gx_prog::spell::Leg> {
    let s = g.regions().slots.get(usize::from(slot))?;
    let (card, face) = (s.card, s.face);
    prog.casting(card, face)
        .iter()
        .find(|c| c.alternative() && c.alt.filter.reads_x())
        .map(|c| c.alt)
}

/// `spell`, in `slot`, as it is announced at an alternative cost whose leg reads X (CR
/// 107.3a, 118.9); `None` when no leg does. The listing hands the spell in without the
/// `{X}` that cost replaces, but X still counts in its mana value on the stack (202.3e).
fn at_alt<'a, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'a>,
    slot: u16,
) -> Option<Spell<'a>> {
    let prog = cx.env.derive.prog;
    alt_leg(cx.g, prog, slot)?;
    // Engine point (CR 202.3e, wrong): the X of an alternative cost changes no target.
    if gx_state::mutant::on("alt-cost-x-changes-no-target") {
        return Some(Spell { x: 0, ..*spell });
    }
    let s = cx.g.regions().slots.get(usize::from(slot))?;
    let x = prog.spell(s.card, s.face)?.x;
    Some(Spell { x, ..*spell })
}

/// Whether some X lets the leg of `spell`'s alternative cost that reads X be paid and its
/// targets be chosen, each at the mana value that X gives (CR 107.3a, 118.9, 601.2c).
pub(in crate::control) fn alt_some<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    (slot, seat): (u16, u8),
) -> Result<bool, StepError> {
    let s = at_alt(cx, spell, slot).unwrap_or(*spell);
    Ok(first(cx, &s, (slot, seat, 0), (true, false))?.is_some())
}

/// Whether the targets of `spell` at an alternative cost whose leg reads X move with that
/// X ([`moves`]): [`alt_some`] then judges them, and not the targets at X = 0.
pub(in crate::control) fn alt_moves<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    slot: u16,
) -> Result<bool, StepError> {
    match at_alt(cx, spell, slot) {
        Some(s) => moves(cx, &s, slot),
        None => Ok(false),
    }
}

/// Whether `spell`, in `slot`, has a spec or a cost leg that reads X ([`reads`], [`leg`]).
pub(in crate::control) fn needs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    slot: u16,
    alt: bool,
) -> bool {
    let prog = cx.env.derive.prog;
    reads(prog, spell)
        || leg(cx.g, prog, slot).is_some()
        || (alt && alt_leg(cx.g, prog, slot).is_some())
        || varies(cx, spell, slot).unwrap_or(false)
}

/// Whether the X of `spell`, in `slot`, is bounded through its mana value: by its targets
/// ([`moves`]) or by a rule that forbids spells of some mana values (CR 601.3a).
pub(in crate::control) fn varies<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    slot: u16,
) -> Result<bool, StepError> {
    Ok(moves(cx, spell, slot)? || spell.x != 0 && ban::bounds(cx, slot)?)
}

/// Whether X = 0 is all that an alternative cost of the spell in `slot` allows and a rule
/// against casting forbids it (CR 107.3b, 601.3a).
pub(in crate::control::cast) fn alt_banned<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<bool, StepError> {
    // Wrong on purpose under a mutant: X is 0 at every alternative cost.
    let zero = alt_leg(cx.g, cx.env.derive.prog, slot).is_none()
        || gx_state::mutant::on("cast-ban-zeroes-the-x-of-an-alternative-cost");
    Ok(zero && ban::window(cx, slot, 0)?.is_some_and(|m| m & 1 == 0))
}

/// Whether the legal targets of `spell`, a spell cast from `slot`, can change with X
/// through its mana value (CR 202.3e): it has `{X}` and a target, and some permanent has
/// protection from a mana value (702.16a); or a target of a mode reads X ([`of_modes`]). It is the one quality of a source that X
/// changes and a static ability reads: "hexproof from" names colours and card types, a
/// player has no protection from a quality, and an ability's source has its own value.
pub(in crate::control) fn moves<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    slot: u16,
) -> Result<bool, StepError> {
    if spell.x == 0 || slot == u16::MAX || spell.targets.is_empty() {
        return Ok(false);
    }
    // Engine point (CR 700.2a, wrong): a mode with a target at some X is chosen with any other.
    if of_modes(spell) && !gx_state::mutant::on("mode-target-x-alone") {
        return Ok(true);
    }
    // Engine point (CR 202.3e, wrong): X is announced as if it changed no target.
    if gx_state::mutant::on("x-ignores-the-spells-mana-value") {
        return Ok(false);
    }
    // Each X the rule leaves is judged with the targets and modes together.
    if ban::bounds(cx, slot)? {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let layout = cx.layout_seats();
    let here = super::super::named_slots(cx, IN_PLAY, layout);
    let v = cx.d.view();
    let spill = (v.chars_spill, &*cx.g.regions().patches);
    Ok(super::super::ascending(here).any(|i| {
        chars::get(&v, usize::from(i)).is_some_and(|e| chars::protected_by_value(prog, spill, &e))
    }))
}

/// Whether some X of the spell `at` can be announced when its targets move with X
/// ([`moves`]); false when they do not.
pub(in crate::control) fn raised<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    kicked: bool,
) -> Result<bool, StepError> {
    Ok(moves(cx, spell, at.0)? && first(cx, spell, at, (false, kicked))?.is_some())
}

/// The X of window `w` still in `m` at which `spell`'s targets can be chosen, each judged
/// with the mana value it gives the spell ([`holds`]).
fn moved_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    (w, mut m): (u16, u64),
    (alt, kicked): (bool, bool),
) -> Result<u64, StepError> {
    let was = cx.x_value;
    let mut out = 0;
    while m != 0 {
        let b = m.trailing_zeros();
        m &= m - 1;
        let x = u8::try_from(u32::from(w) * 64 + b).unwrap_or(u8::MAX);
        cx.x_value = x.saturating_mul(spell.x);
        let ok = holds(cx, spell, at, (w, b), (alt, kicked));
        cx.x_value = was;
        out |= u64::from(ok?) << b;
    }
    Ok(out)
}

/// Whether `spell` can take every target it needs at X = 64 * `w` + `b`, with
/// `Ctx::x_value` set for that X (CR 601.2c): a legal candidate for each required target of
/// the chosen modes and costs (700.2c, 702.33g), distinct ones within a word (115.3), and as
/// many as a word that X counts asks for (107.3a).
fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    (w, b): (u16, u32),
    (alt, kicked): (bool, bool),
) -> Result<bool, StepError> {
    let (slot, seat, _) = at;
    let prog = cx.env.derive.prog;
    if super::super::super::count::window_for(cx, spell, at, w, (kicked, None))? >> b & 1 == 0 {
        return Ok(false);
    }
    let r = cx.g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return Ok(false);
    };
    let (card, face, on_stack) = (s.card, s.face, s.zone == gx_state::zone::stack(r.n));
    let o = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    let chosen = spell.modes == 0 || crate::control::cast::mode_of(cx.g, o) != 0;
    let casting = cx.env.has_casting;
    let picked = if on_stack && chosen {
        modes::range_with(cx.g, prog, spell, o, casting)
    } else if of_modes(spell) {
        // CR 700.2a, 601.2b: as many modes as it must choose, each with its targets at this one X.
        let need = u32::from(prog.mode_pick(spell.routine).least());
        return modes::hold_at(cx, spell, (o, seat), (0, need), w * 64 + b as u16);
    } else if u16::from(spell.modes) | spell.divide != 0 {
        let skip = if casting {
            crate::control::cast::origin::inactive_alt_mask_for(prog, card, face, alt)
        } else {
            0
        };
        return modes::feasible(cx, spell, slot, seat, (kicked, skip));
    } else {
        let skip = if casting {
            crate::control::cast::origin::inactive_alt_mask_for(prog, card, face, alt)
        } else {
            0
        };
        modes::Picked::all(spell.targets.len()).without(joint::inactive_mask(
            spell.targets,
            kicked,
            skip,
        ))
    };
    picked_hold(cx, spell, at, (w, b), picked)
}

/// Whether each target `picked` of `spell` has a legal candidate at X = 64 * `w` + `b`,
/// with `Ctx::x_value` set for it, and distinct ones within a word (CR 601.2c, 115.3).
pub(in crate::control::cast) fn picked_hold<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    (w, b): (u16, u32),
    picked: modes::Picked,
) -> Result<bool, StepError> {
    let (slot, seat, _) = at;
    let up_to = upto::mask(cx, (spell.targets, spell.routine), seat);
    let mut unused = 0u8;
    for (i, t) in spell.targets.iter().enumerate().take(8) {
        if !picked.has(i) {
            unused |= 1 << i;
        } else if !upto::optional(up_to, i) {
            let found = if t.filter.reads_x() {
                spec_window(cx, t, at, w)? >> b & 1 != 0
            } else if t.filter.needs & gx_prog::filter::needs::TARGETS != 0 {
                joint::spec(cx, spell, t, slot, seat)?
            } else {
                super::super::first_candidate(cx, t, slot, (seat, 0))?.is_some()
            };
            if !found {
                return Ok(false);
            }
        }
    }
    let n = spell.targets.len().min(8);
    Ok(!upto::has_required_distinct(up_to)
        || joint::distinct_words(cx, spell.targets, 0..n, up_to, unused, slot, (seat, 0))?)
}

/// Whether the spell in `slot` announces an X: one in its mana cost, or one
/// its additional cost pays ([`super::super::x_leg`], CR 107.3a).
fn announces<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    slot: u16,
) -> bool {
    spell.x != 0 || crate::control::cast::x_leg::announces(cx.g, cx.env.derive.prog, slot)
}

/// The X values of window `w` at which some object may pay `l` for the spell
/// `at.0` (CR 601.2b, 601.2h): the leg tried at each X still in `m`.
fn leg_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &gx_prog::spell::Leg,
    (slot, seat): (u16, u8),
    (w, mut m): (u16, u64),
) -> Result<u64, StepError> {
    let Some(inc) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
    else {
        return Ok(0);
    };
    let o = ObjRef {
        slot,
        incarnation: inc,
    };
    let was = cx.cost_x;
    let mut out = 0;
    while m != 0 {
        let b = m.trailing_zeros();
        m &= m - 1;
        cx.cost_x = gx_prog::filter::x_i16(u32::from(w) * 64 + b);
        let mut any = false;
        crate::control::cast::costs::each(cx, o, seat, l, |_| {
            any = true;
            false
        })?;
        out |= u64::from(any) << b;
    }
    cx.cost_x = was;
    Ok(out)
}

/// The X values 64 * `w` and up for which spec `t` has a legal candidate, 64
/// at a time (CR 601.2c): each candidate's [`gx_prog::filter::x_mask_from`],
/// ORed, stopping when every value is in.
fn spec_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Target,
    (slot, seat, src): (u16, u8, u32),
    w: u16,
) -> Result<u64, StepError> {
    let Some(base) = w.checked_mul(64) else {
        return Ok(0);
    };
    if !t.filter.reads_x() {
        let any = super::super::first_candidate(cx, t, slot, (seat, src))?.is_some();
        return Ok(if any { !0 } else { 0 });
    }
    let mut m = 0u64;
    if t.players {
        let n = cx.seats().min(8) as u32;
        let live = t.seats(cx.live_mask(), seat);
        if (0..n).any(|s| live & (1 << s) != 0) {
            // A seat is never tested against the filter (CR 115.1).
            return Ok(!0);
        }
    }
    if t.zones == 0 {
        return Ok(m);
    }
    cx.pull(ViewId::Chars)?;
    let proposed = super::super::proposed_spell(cx, slot, src);
    let (src, colours, q) = super::super::resolve_source_pulled(cx, slot, src);
    let mut fx = crate::filter_cx::prepare(cx, &t.filter, seat, src, q)?;
    fx.proposed_spell = proposed;
    let layout = cx.layout_seats();
    for si in super::super::ascending(super::super::named_slots(cx, t.zones, layout)) {
        let Some(inc) =
            cx.g.regions()
                .slots
                .get(usize::from(si))
                .map(|s| s.incarnation)
        else {
            break;
        };
        if si == slot {
            continue;
        }
        let v = ObjRef {
            slot: si,
            incarnation: inc,
        }
        .to_u32();
        m |= target::legal_x_mask_prepared(cx, t, v, seat, (colours, q), &fx, base)?;
        if m == !0 {
            break;
        }
    }
    Ok(m)
}

fn slot_kicked<G: GameStore>(g: &mut G, slot: u16) -> bool {
    let r = g.regions();
    r.slots.get(usize::from(slot)).is_some_and(|s| {
        gx_state::zone::kind(s.zone, r.n) == gx_state::zone::ZoneKind::Stack
            && gx_prog::casting::kick::total(crate::act::lki::slot_kicks(s)) != 0
    })
}

fn kick_skips(t: &gx_prog::spell::Target, kicked: bool) -> bool {
    (kicked && t.unkicked_only) || (!kicked && t.kicked_only)
}

/// `m` cut to the X values of window `w` that each cost leg of `legs` can pay.
fn legs_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    legs: [Option<gx_prog::spell::Leg>; 2],
    of: (u16, u8),
    (w, mut m): (u16, u64),
) -> Result<u64, StepError> {
    for l in legs.into_iter().flatten() {
        m = leg_window(cx, &l, of, (w, m))?;
    }
    Ok(m)
}

/// The X of window `w` that a rule against casting leaves the spell of `seat` in `slot` (CR
/// 601.3a), and of them those that a cost paid with X objects or life allows (107.3a); every
/// X when no such rule bounds it.
fn ban_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, seat): (u16, u8),
    w: u16,
) -> Result<u64, StepError> {
    Ok(match ban::window(cx, slot, w)? {
        Some(left) => left & crate::control::cast::x_leg::window(cx, (slot, seat), w),
        None => !0,
    })
}

/// The X values of window `w` that leave every X-reading target spec of
/// `spell` a legal candidate (CR 601.2b, 601.2c): the AND of the specs'
/// windows. A spell with no `{X}` announces none, so only X = 0.
fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    w: u16,
    (alt, kicked): (bool, bool),
) -> Result<u64, StepError> {
    let has_kick = super::super::super::announce::has_kick_targets(spell);
    let kicked = kicked || (has_kick && slot_kicked(cx.g, at.0));
    let leg = leg(cx.g, cx.env.derive.prog, at.0);
    let alt_l = alt
        .then(|| alt_leg(cx.g, cx.env.derive.prog, at.0))
        .flatten();
    let has_x = (!alt && announces(cx, spell, at.0))
        || (alt && crate::control::cast::x_leg::announces(cx.g, cx.env.derive.prog, at.0))
        || leg.is_some()
        || alt_l.is_some();
    let mut m = if has_x {
        !0
    } else if w == 0 {
        1
    } else {
        0
    };
    m &= ban_window(cx, (at.0, at.1), w)?;
    if m != 0 && moves(cx, spell, at.0)? {
        m = legs_window(cx, [leg, alt_l], (at.0, at.1), (w, m))?;
        return moved_window(cx, spell, at, (w, m), (alt, kicked));
    }
    // The wrong engine (scoped point `CostXCountSkipped`) does not hold an X
    // paid by the additional cost to the legal targets of its word.
    let skip = gx_state::mutant::on("x-cost-count-unbounded");
    if m != 0 && !skip {
        m &= super::super::super::count::window_for(cx, spell, at, w, (kicked, None))?;
    }
    if m != 0 && !gx_state::mutant::on("cost-x-leg-ignored") {
        m = legs_window(cx, [leg, alt_l], (at.0, at.1), (w, m))?;
    }
    let up_to = cx.env.derive.prog.up_to_targets(spell.routine);
    for (i, t) in spell.targets.iter().enumerate() {
        // 702.174m: a gift-only target is only chosen after a promise.
        // 115.6, 601.2c: an "up to" target may be left unchosen.
        if m == 0 || t.gift_only || (has_kick && kick_skips(t, kicked)) || upto::optional(up_to, i)
        {
            continue;
        }
        if t.filter.reads_x() {
            m &= spec_window(cx, t, at, w)?;
        }
    }
    Ok(m)
}

/// The X values up to `hi` that `spell`'s X-reading targets allow (CR 601.2b,
/// 601.2c); every value when no spec reads X.
pub(in crate::control) fn allowed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    hi: u8,
) -> Result<XSet, StepError> {
    if !needs(cx, spell, at.0, false) {
        return Ok(XSet([!0; WINDOWS as usize]));
    }
    let mut out = XSet::default();
    for w in 0..=u16::from(hi) / 64 {
        if let Some(slot) = out.0.get_mut(usize::from(w)) {
            *slot = window(cx, spell, at, w, (false, false))?;
        }
    }
    Ok(out)
}

/// Whether `x` is allowed by `spell`'s X-reading targets and cost legs (CR 601.2b, 601.2c).
pub(in crate::control) fn allows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    x: u16,
    alt: bool,
) -> Result<bool, StepError> {
    Ok(!needs(cx, spell, at.0, alt)
        || (window(cx, spell, at, x / 64, (alt, false))? >> (x % 64)) & 1 != 0)
}

/// The X under 64 that [`allows`] for the printed cost, a bit each. `kicked`: as if a kicker were
/// paid.
pub(in crate::control) fn under<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    kicked: bool,
) -> Result<u64, StepError> {
    if !needs(cx, spell, at.0, false) {
        return Ok(!0);
    }
    window(cx, spell, at, 0, (false, kicked))
}

/// Pushes every allowed X in `0..=hi` into `sink`, 64 values per window.
pub(in crate::control) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    (hi, alt): (u16, bool),
    sink: &mut Sink,
) -> Result<(), StepError> {
    for w in 0..=hi / 64 {
        let base = u32::from(w) * 64;
        let span = (u32::from(hi) - base + 1).min(64);
        let mut m = window(cx, spell, at, w, (alt, false))?
            & if span < 64 { (1u64 << span) - 1 } else { !0 };
        if m == !0 {
            if !sink.push_range(code(class::CHOOSE, base), 64) {
                return Ok(());
            }
            continue;
        }
        while m != 0 {
            let b = m.trailing_zeros();
            m &= m - 1;
            if !sink.push(code(class::CHOOSE, base + b)) {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// The least X that leaves every X-reading target spec a legal candidate, if
/// any (CR 601.2c, 734): `Some(0)` when no spec reads X.
pub(in crate::control) fn first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    (alt, kicked): (bool, bool),
) -> Result<Option<u8>, StepError> {
    if !needs(cx, spell, at.0, alt) {
        return Ok(Some(0));
    }
    for w in 0..WINDOWS {
        let m = window(cx, spell, at, w, (alt, kicked))?;
        if m != 0 {
            return Ok(u8::try_from(u32::from(w) * 64 + m.trailing_zeros()).ok());
        }
    }
    Ok(None)
}

/// The least X at which object `v` is a legal target of `t` for the spell in `slot`, if any (CR
/// 107.3a, 601.2c).
pub(in crate::control) fn least<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Target,
    (slot, seat, src): (u16, u8, u32),
    v: ObjRef,
) -> Result<Option<u8>, StepError> {
    cx.pull(ViewId::Chars)?;
    let proposed = super::super::proposed_spell(cx, slot, src);
    let (src, colours, q) = super::super::resolve_source_pulled(cx, slot, src);
    let mut fx = crate::filter_cx::prepare(cx, &t.filter, seat, src, q)?;
    fx.proposed_spell = proposed;
    for w in 0..WINDOWS {
        let v = v.to_u32();
        let m = target::legal_x_mask_prepared(cx, t, v, seat, (colours, q), &fx, w * 64)?;
        if m != 0 {
            return Ok(u8::try_from(u32::from(w) * 64 + m.trailing_zeros()).ok());
        }
    }
    Ok(None)
}

/// The X under 64 at which object `v` is a legal target of `t` for the spell in `slot`, a bit each
/// (CR 107.3a, 601.2c).
pub(in crate::control) fn at_which<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: &Target,
    (slot, seat, src): (u16, u8, u32),
    v: ObjRef,
) -> Result<u64, StepError> {
    cx.pull(ViewId::Chars)?;
    let proposed = super::super::proposed_spell(cx, slot, src);
    let (src, colours, q) = super::super::resolve_source_pulled(cx, slot, src);
    let mut fx = crate::filter_cx::prepare(cx, &t.filter, seat, src, q)?;
    fx.proposed_spell = proposed;
    target::legal_x_mask_prepared(cx, t, v.to_u32(), seat, (colours, q), &fx, 0)
}

/// Whether `t` has a legal candidate at some X (CR 601.2c).
pub(super) fn spec<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    t: &Target,
    slot: u16,
    seat: u8,
) -> Result<bool, StepError> {
    // X = 0 only for a spell that announces none.
    let announces = announces(cx, spell, slot);
    for w in 0..if announces { WINDOWS } else { 1 } {
        let m = spec_window(cx, t, (slot, seat, 0), w)?;
        if m != 0 && (announces || m & 1 != 0) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether some X completes the cast of `spell` (CR 601.2c, 734): any X the
/// targets and cost legs allow, or X = 0 when cast for free (CR 107.3b).
pub(in crate::control) fn completable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    (free, alt): (bool, bool),
) -> Result<bool, StepError> {
    if free {
        return Ok(window(cx, spell, at, 0, (alt, false))? & 1 != 0);
    }
    Ok(first(cx, spell, at, (alt, false))?.is_some())
}
