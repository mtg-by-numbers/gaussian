//! Castability of a target spec that reads the announced X (CR 107.3a, 601.2b,
//! 601.2c). X is announced before targets are chosen, so a cast is only
//! completable when some X leaves every X-reading target spec a legal target;
//! otherwise it would be reversed (CR 734). A spec's [`window`] is the set of X
//! (64 values at a time) at which some candidate passes the filter
//! ([`gx_prog::filter::x_mask_from`]), the specs AND together, and the
//! announcement offers only those X ([`XSet`]). The listing pays the least such
//! X ([`first`]): payable at it exactly when payable at some X in the set.

use gx_prog::spell::{Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;
use gx_view::derive::ViewId;

use super::super::upto;
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Sink, class, code};
use crate::target;

/// The 64-value windows of X an `x_max` of a byte spans.
const WINDOWS: u16 = 4;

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
    let (src, colours, q) = super::super::resolve_source_pulled(cx, slot, src);
    let fx = crate::filter_cx::prepare(cx, &t.filter, seat, src, q)?;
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

/// The X values of window `w` that leave every X-reading target spec of
/// `spell` a legal candidate (CR 601.2b, 601.2c): the AND of the specs'
/// windows. A spell with no `{X}` announces none, so only X = 0.
fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    w: u16,
    alt: bool,
) -> Result<u64, StepError> {
    let layout = cx.layout_seats();
    let kicked =
        cx.g.regions()
            .slots
            .get(usize::from(at.0))
            .is_some_and(|s| {
                gx_state::zone::kind(s.zone, layout) == gx_state::zone::ZoneKind::Stack
                    && gx_prog::casting::kick::total(crate::act::lki::slot_kicks(s)) != 0
            });
    window_for(cx, spell, at, w, (alt, kicked))
}

fn window_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    w: u16,
    (alt, kicked): (bool, bool),
) -> Result<u64, StepError> {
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
    // The wrong engine (scoped point `CostXCountSkipped`) does not hold an X
    // paid by the additional cost to the legal targets of its word.
    let skip = gx_state::mutant::on("x-cost-count-unbounded");
    if m != 0 && !skip {
        m &= super::super::super::count::window_for(cx, spell, at, w, kicked)?;
    }
    if m != 0 && !gx_state::mutant::on("cost-x-leg-ignored") {
        for l in [leg, alt_l].into_iter().flatten() {
            m = leg_window(cx, &l, (at.0, at.1), (w, m))?;
        }
    }
    let up_to = cx.env.derive.prog.up_to_targets(spell.routine);
    for (i, t) in spell.targets.iter().enumerate() {
        // 702.174m: a gift-only target is only chosen after a promise.
        // 115.6, 601.2c: an "up to" target may be left unchosen.
        let skip_k = (kicked && t.unkicked_only) || (!kicked && t.kicked_only);
        if m == 0 || t.gift_only || skip_k || upto::optional(up_to, i) {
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
            *slot = window(cx, spell, at, w, false)?;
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
    Ok(!needs(cx, spell, at.0, alt) || (window(cx, spell, at, x / 64, alt)? >> (x % 64)) & 1 != 0)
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
        let mut m =
            window(cx, spell, at, w, alt)? & if span < 64 { (1u64 << span) - 1 } else { !0 };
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
    alt: bool,
) -> Result<Option<u8>, StepError> {
    first_for(cx, spell, at, (alt, false))
}

pub(in crate::control) fn first_for<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spell: &Spell<'_>,
    at: (u16, u8, u32),
    (alt, kicked): (bool, bool),
) -> Result<Option<u8>, StepError> {
    if !needs(cx, spell, at.0, alt) {
        return Ok(Some(0));
    }
    for w in 0..WINDOWS {
        let m = if kicked {
            window_for(cx, spell, at, w, (alt, true))?
        } else {
            window(cx, spell, at, w, alt)?
        };
        if m != 0 {
            return Ok(u8::try_from(u32::from(w) * 64 + m.trailing_zeros()).ok());
        }
    }
    Ok(None)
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
        return Ok(window(cx, spell, at, 0, alt)? & 1 != 0);
    }
    Ok(first(cx, spell, at, alt)?.is_some())
}
