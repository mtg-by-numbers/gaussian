//! `gx-core::control::step::untap`: the untap turn-based action (CR 502.3)
//! and next-untap locks (CR 502.3, 611.2a, 701.43, 701.43a).
//!
//! Permanents the active seat controls untap simultaneously (one event batch).
//! A locked permanent holds a `LinkSet` record with link [`EXERT_LINK`] whose
//! `value` stores the bitmask of the seats whose next untap step skips it (bits
//! `0..8`: exerted, CR 701.43a, or "your next untap step", CR 109.5) and
//! [`SKIP_UNTAP_BIT`] (bit 8) for a controller-following "doesn't untap during
//! its controller's next untap step" lock (CR 502.3, 611.2a). During active
//! seat `a`'s untap step, any permanent with bit `a` set, or with
//! [`SKIP_UNTAP_BIT`] set while its current layer-2 controller is `a`, is
//! skipped and the matching bit(s) are cleared from the record (`LinkClear`
//! when no other bit remains or the owner left, else `LinkSet` with the
//! remaining bits), so the permanent untaps on its controller's following untap
//! step.
//!
//! A permanent whose signature says it does not untap (CR 502.3, the rules
//! layer's spare bit; `chars::cant_untap`) is skipped too. Its exert or
//! next-untap mark, if any, still clears at that step: the next untap step has
//! happened, so the one-shot effect is used up even when another effect also
//! kept it tapped.
//!
//! A row `UNTAP_SKIP` says it of card types instead: the seat's own permanents of those types, or every
//! player's, whatever is of that kind in the step (CR 611.2c). The rows of the seat join, and all go
//! as the step ends.
//!
//! "You may choose not to untap" ([`ask`], CR 502.3) needs no mark: the picks of the open list are
//! left out of the batch its answer stages. A program without a player rule is asked one flag.
//!
//! Limits on how many untap ([`limit`], CR 502.3) turn that list around: it is of what untaps.
//!
//! Cost: one free-mask check (`none_used(r.links_free, r.links.len())`) per
//! untap step when no link records are live; the cold helpers run only when
//! at least one link record exists.

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, View, ViewId};

use super::super::activate::SLOT_WORDS;
use super::super::combat::require::{EXERT_LINK, SKIP_UNTAP_BIT};
use super::super::combat::{SlotSet, members};
use super::{Ctx, FLAGS, GameStore, StepError, choose, ends, entry, flag, pc, propose, stage};
use crate::marks::link::{UNTAP_SKIP, UNTAP_SKIP_ALL};

pub(in crate::control) mod limit;

/// Up to 1,280 slots (the eight-seat store's S), one bit per slot.
struct SlotBits([u64; 20]);

impl SlotBits {
    const EMPTY: Self = Self([0; 20]);

    fn set(&mut self, slot: u16) {
        let i = usize::from(slot);
        if let Some(w) = self.0.get_mut(i / 64) {
            *w |= 1u64 << (i % 64);
        }
    }

    fn has(&self, slot: u16) -> bool {
        let i = usize::from(slot);
        self.0
            .get(i / 64)
            .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }
}

/// Permanents locked for the active seat's untap step.
struct Exerted {
    /// Slots that must stay tapped during this untap step.
    skip: SlotBits,
    /// Slots whose [`SKIP_UNTAP_BIT`] matched the active seat as its current
    /// layer-2 controller and must be cleared when this untap step finishes.
    ctl_clear: SlotBits,
    /// The card types of which the active seat's own permanents stay tapped in this step.
    own: u16,
    /// The card types of which every player's permanents do.
    all: u16,
    any: bool,
}

impl Exerted {
    const EMPTY: Self = Self {
        skip: SlotBits::EMPTY,
        ctl_clear: SlotBits::EMPTY,
        own: 0,
        all: 0,
        any: false,
    };

    /// Adds the card types of the [`UNTAP_SKIP`] row `value`, if it is about `seat`'s untap step.
    fn join(&mut self, value: u16, seat: usize) {
        // Engine point (CR 502.3): wrong, the first untap step of any player is the one.
        if usize::from(value & 7) != seat && !gx_state::mutant::on("untap-skip-any-seat") {
            return;
        }
        let types = (value & !UNTAP_SKIP_ALL) >> 3;
        // Engine point (CR 611.2a): wrong, two such effects do not join.
        if self.own == 0 || !gx_state::mutant::on("untap-skips-do-not-join") {
            self.own |= types;
        }
        if value & UNTAP_SKIP_ALL != 0 {
            self.all |= types;
        }
        self.any = true;
    }
}

/// Current controller of live slot `si`, reading layer 2 from `view` when
/// present (CR 613.1b, D12).
fn controller_of(slots: &[Slot], view: &View<'_>, si: u16) -> Option<usize> {
    let i = usize::from(si);
    let base = slots.get(i)?.controller();
    let ctl = chars::get(view, i).map_or(base, |e| e.controller());
    Some(usize::from(ctl))
}

/// Collects every live permanent locked for `seat`'s next untap step: exerted
/// by `seat` (CR 701.43a) or carrying [`SKIP_UNTAP_BIT`] while currently
/// controlled by `seat` (CR 502.3, 611.2a). `any` is also true when a stale or
/// untapped matching [`EXERT_LINK`] row exists, so [`clear`] still reclaims it.
#[inline(never)]
fn collect<G: GameStore>(g: &mut G, view: &View<'_>, seat: usize) -> Exerted {
    let mut out = Exerted::EMPTY;
    let Some(bit) = 1u16.checked_shl(seat as u32) else {
        return out;
    };
    let r = g.regions();
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            break;
        };
        if rec.link == UNTAP_SKIP {
            out.join(rec.value, seat);
        }
        if rec.link != EXERT_LINK {
            continue;
        }
        // Engine point (CR 701.43a): wrong, an exerted permanent untaps anyway.
        let bit_hit = rec.value & bit != 0 && !gx_state::mutant::on("exert-untaps-anyway");
        let has_ctl = rec.value & SKIP_UNTAP_BIT != 0;
        if !bit_hit && !has_ctl {
            continue;
        }
        let resolved = store::resolve(r.slots, ObjRef::from_u32(rec.owner));
        let ctl_hit =
            has_ctl && resolved.is_none_or(|si| controller_of(r.slots, view, si) == Some(seat));
        if !bit_hit && !ctl_hit {
            continue;
        }
        out.any = true;
        if let Some(si) = resolved {
            out.skip.set(si);
            if ctl_hit {
                out.ctl_clear.set(si);
            }
        }
    }
    out
}

/// Whether the [`UNTAP_SKIP`] row `value` ends with the untap step of the seat of `bit`.
fn skip_ends(value: u16, bit: u16) -> bool {
    // Engine point (CR 611.2a): wrong, the step ends none of them.
    1u16.checked_shl(u32::from(value & 7)) == Some(bit)
        && !gx_state::mutant::on("untap-skip-never-ends")
}

/// Collects up to `ops.len()` [`UNTAP_SKIP`] rows of the seat of `bit`, and [`EXERT_LINK`] rows matching `bit` or
/// `ctl_clear` as `(row, owner, remaining_mask)`; `remaining_mask == 0` clears
/// the row.
fn next_clears<G: GameStore>(
    g: &mut G,
    bit: u16,
    ctl_clear: &SlotBits,
    ops: &mut [(usize, u32, u16)],
) -> usize {
    let mut k = 0;
    let r = g.regions();
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        if k == ops.len() {
            break;
        }
        let Some(rec) = r.links.get(i) else {
            break;
        };
        if rec.link == UNTAP_SKIP
            && skip_ends(rec.value, bit)
            && let Some(op) = ops.get_mut(k)
        {
            *op = (i, rec.owner, 0);
            k += 1;
        }
        if rec.link != EXERT_LINK {
            continue;
        }
        let bit_hit = rec.value & bit != 0;
        let resolved = store::resolve(r.slots, ObjRef::from_u32(rec.owner));
        let ctl_hit =
            rec.value & SKIP_UNTAP_BIT != 0 && resolved.is_none_or(|si| ctl_clear.has(si));
        if !bit_hit && !ctl_hit {
            continue;
        }
        let drop = (if bit_hit { bit } else { 0 }) | (if ctl_hit { SKIP_UNTAP_BIT } else { 0 });
        let rest = rec.value & !drop;
        let keep = rest != 0 && resolved.is_some();
        if let Some(slot) = ops.get_mut(k) {
            *slot = (i, rec.owner, if keep { rest } else { 0 });
            k += 1;
        }
    }
    k
}

/// Consumes `seat`'s bit and any matched [`SKIP_UNTAP_BIT`] from every live
/// [`EXERT_LINK`] row at `seat`'s untap step (CR 502.3, 611.2a, 701.43a),
/// emitting `LinkClear` when no other bit remains (or the owner left) and
/// `LinkSet` otherwise.
#[inline(never)]
fn clear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: usize,
    ctl_clear: &SlotBits,
) -> Result<(), StepError> {
    let Some(bit) = 1u16.checked_shl(seat as u32) else {
        return Ok(());
    };
    // Engine point `exert-never-clears` (CR 701.43a): the exert mark outlasts
    // the next untap step.
    if gx_state::mutant::on("exert-never-clears") {
        return Ok(());
    }
    let mut ops = [(0usize, 0u32, 0u16); 16];
    loop {
        let k = next_clears(cx.g, bit, ctl_clear, &mut ops);
        if k == 0 {
            return Ok(());
        }
        let b = cx.batch()?;
        for &(row, owner, rest) in ops.iter().take(k) {
            let ev = if rest == 0 {
                Event::new(K::LinkClear, b).with_c(row as u32)
            } else {
                Event::new(K::LinkSet, b)
                    .with_a(owner)
                    .with_b(u32::from(EXERT_LINK) | (u32::from(rest) << 16))
            };
            cx.emit_with(&ev, &[])?;
        }
    }
}

/// CR 122.1d: a permanent with a stun counter that would become untapped
/// has one stun counter removed instead; otherwise it untaps (CR 701.26a).
fn untap_event<G: GameStore>(g: &mut G, o: ObjRef) -> Event {
    let r = g.regions();
    r.slots.get(usize::from(o.slot)).map_or_else(
        || Event::untap(0, o.to_u32()),
        |s| crate::stun::untap_or_unstun(o.slot, r.counter_spill, s),
    )
}

/// Whether the permanent `o`, controlled by another seat `ctl`, untaps in the active seat's untap
/// step: `ctl` has a rule that untaps it in each other player's untap step (CR 502.3, 611.3a).
/// `seats` is what this step knows of the seats: a bit in the first for each it asked about, one
/// in the second for each that has such a rule.
fn also_untaps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seats: &mut (u16, u16),
    (ctl, o): (u8, ObjRef),
) -> Result<bool, StepError> {
    use crate::control::player_rules as rules;
    let bit = 1u16.checked_shl(u32::from(ctl)).unwrap_or(0);
    if !cx.env.derive.prog.has_player_rules() {
        return Ok(false);
    }
    if seats.0 & bit == 0 {
        seats.0 |= bit;
        if rules::untaps_in_others(cx, ctl)? {
            seats.1 |= bit;
        }
    }
    Ok(seats.1 & bit != 0
        && !gx_state::mutant::on("untap-others-steps-ignored")
        && rules::untaps_others(cx, ctl, o)?)
}

/// The untap step's turn-based actions (CR 502.1, 502.2, 502.3, 703.4a to
/// 703.4c): phasing, then day and night, then the active seat's permanents
/// untap (`here`: the active seat is still in the game).
///
/// A seat that may choose what stays tapped is asked between the two (CR 502.3): the frame goes
/// back to [`pc::ACTIONS`] with [`flag::DISCARDING`], which here says that the question was asked.
/// Its answer untaps the rest ([`rows_but`]), so all that is left then is to use up the locks.
pub(super) fn step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
    here: bool,
) -> Result<(), StepError> {
    if cx.read(usize::from(f) + FLAGS, 1) as u8 & flag::DISCARDING != 0 {
        let held = held(cx, a)?;
        return match held.any && here {
            true => clear(cx, a, &held.ctl_clear),
            false => Ok(()),
        };
    }
    // Engine point (CR 703.4a): wrong, the permanents untap before phasing.
    let early = here && gx_state::mutant::on("untap-before-phase-in");
    if early {
        untap(cx, f, a)?;
    }
    // CR 702.26f, 502.3: a "for as long as" effect whose source phased out has ended before the
    // permanents untap, so what it had taken untaps with its own controller's. Engine point:
    // wrong, it lasts until the next check, in the upkeep.
    if crate::control::phasing::untap(cx)? && !gx_state::mutant::on("phasing-ends-effects-late") {
        super::ends::end_all(cx, f)?;
    }
    // CR 703.4b, 732.2: day and night, after phasing and before untapping.
    crate::control::daynight::untap(cx, f)?;
    if here && !early && !ask(cx, f, a)? {
        untap(cx, f, a)?;
    }
    Ok(())
}

/// CR 502.3: asks the active seat which of its permanents that "may stay tapped" do, as one pick
/// list of those that would untap; `false` when there is none, and nothing is asked. The rule is
/// a player rule of the permanent itself ([`KEEP_TAPPED`](gx_prog::player_rule::kind::KEEP_TAPPED)).
/// When a limit lets fewer untap than would, the one list is of what untaps ([`limit`]).
fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<bool, StepError> {
    let mut may = SlotBits::EMPTY;
    let mut any = false;
    super::player_rules::keep_tapped(cx, a as u8, |slot| {
        may.set(slot);
        any = true;
    })?;
    // Engine point (CR 502.3): wrong, the player is not asked, and everything untaps.
    let any = any && !gx_state::mutant::on("untap-choice-not-asked");
    if !any && !limit::may_be(cx.env.derive.prog) {
        return Ok(false);
    }
    ask_which(cx, (f, a), any.then_some(&may))
}

/// [`ask`] once some permanent may stay tapped (`may`) or a limit can be there.
#[cold]
#[inline(never)]
fn ask_which<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, a): (u16, usize),
    may: Option<&SlotBits>,
) -> Result<bool, StepError> {
    let limits = match limit::may_be(cx.env.derive.prog) {
        true => limit::gather(cx, a as u8)?,
        false => limit::Limits::NONE,
    };
    if may.is_none() && limits.none() {
        return Ok(false);
    }
    let held = held(cx, a)?;
    let bf = zone::battlefield(cx.layout_seats());
    let mut go: SlotSet = [0; SLOT_WORDS];
    let mut i = 0;
    while let Some((o, st, _, _)) = entry(cx.g, bf, i) {
        i += 1;
        // Engine point (CR 502.3): wrong, one that stays tapped anyway is offered too.
        let untaps =
            untaps(cx, &held, o.slot) || gx_state::mutant::on("untap-choice-of-the-locked");
        let own = controller_of(cx.g.regions().slots, &cx.d.view(), o.slot) == Some(a);
        if st & status::TAPPED != 0
            && st & status::PHASED_OUT == 0
            && own
            && untaps
            && let Some(w) = go.get_mut(usize::from(o.slot) / 32)
        {
            *w |= 1 << (o.slot % 32);
        }
    }
    let broken = match limits.none() {
        true => 0,
        false => limits.full(cx, &go, 0),
    };
    let (mut offer, mut n, mut owed) = (SlotBits::EMPTY, 0u8, false);
    for si in members(&go, 0) {
        let limited = broken != 0 && limits.over(cx, si) & broken != 0;
        let free = may.is_some_and(|m| m.has(si as u16));
        if free || limited {
            offer.set(si as u16);
            n = n.saturating_add(1);
            owed |= !free;
        }
    }
    if n == 0 {
        return Ok(false);
    }
    let at = usize::from(f) + FLAGS;
    let fl = cx.read(at, 1) as u8;
    let fl = (fl | flag::DISCARDING) & !flag::ACTIONS_DONE;
    cx.set(at, 1, u64::from(fl))?;
    cx.set_pc(f, pc::ACTIONS)?;
    let list = choose::push(
        cx,
        &choose::Spec {
            kind: choose::kind::OBJECT,
            seat: a as u8,
            min: u8::from(owed),
            max: n,
            apnap: false,
            dest: f,
            reg: if broken == 0 { 0 } else { limit::UNTAPS },
        },
    )?;
    let slots = cx.g.regions().slots.len() as u16;
    for slot in (0..slots).filter(|&s| offer.has(s)) {
        choose::object::mark(cx, list, slot)?;
    }
    Ok(true)
}

/// Stages the untap step's batch for the answer to [`ask`], the `Choose` frame at `list`: what
/// would untap, but for what it keeps tapped ([`kept`]). Returns how many rows; none once the player who
/// was asked has left the game (CR 800.4j).
pub(in crate::control) fn rows_but<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    list: usize,
) -> Result<usize, StepError> {
    let a = super::active(cx.g);
    if !choose::has(cx.live_mask(), a) {
        return Ok(0);
    }
    let held = held(cx, usize::from(a))?;
    rows(cx, usize::from(a), &held, Some(list))
}

/// What is locked for seat `a`'s untap step now ([`collect`]): nothing, without a walk, while no
/// link record is live. `chars` is up to date when it returns.
fn held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: usize,
) -> Result<Exerted, StepError> {
    cx.pull(ViewId::Chars)?;
    let r = cx.g.regions();
    if ends::none_used(r.links_free, r.links.len()) {
        return Ok(Exerted::EMPTY);
    }
    let view = cx.d.view();
    Ok(collect(cx.g, &view, a))
}

/// Whether nothing keeps the active seat's tapped permanent in `slot` from untapping.
fn untaps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    held: &Exerted,
    slot: u16,
) -> bool {
    !chars::cant_untap(&cx.d.view(), usize::from(slot))
        && !(held.any && (held.skip.has(slot) || of_types(cx, held.own, slot)))
}

/// Whether the permanent in `slot` has one of the card types `types` now (CR 611.2c: an effect that
/// only says what doesn't untap holds whatever is of its kind in that step).
fn of_types<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    types: u16,
    slot: u16,
) -> bool {
    // Engine point (CR 502.3): wrong, the permanent's types are not looked at.
    if types != 0 && gx_state::mutant::on("untap-skip-any-type") {
        return true;
    }
    types != 0
        && chars::get(&cx.d.view(), usize::from(slot))
            .is_some_and(|e| chars::types(&e) & types != 0)
}

/// CR 502.3: the permanents the active seat controls untap, simultaneously
/// (one event batch); control is the layer-2 controller from `chars` (D12,
/// CR 613.1b). Phased-out permanents are treated as though
/// they do not exist (702.26b); permanents exerted for `a` or carrying a
/// controller-following next-untap lock while controlled by `a` stay tapped
/// for this untap step and clear their matched lock (CR 502.3, 611.2a,
/// 701.43a).
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: u16,
    a: usize,
) -> Result<(), StepError> {
    // Engine point (CR 703.1, 703.4c): wrong, the untap step untaps nothing.
    if gx_state::mutant::on("untap-step-lost") {
        return Ok(());
    }
    // Engine point (CR 703.4c): wrong, the seat after the active one untaps.
    let a = if gx_state::mutant::on("untap-next-seat") {
        (a + 1) % cx.seats()
    } else {
        a
    };
    let held = held(cx, a)?;
    let n = rows(cx, a, &held, None)?;
    propose(cx, f, n)?;
    if held.any {
        clear(cx, a, &held.ctl_clear)?;
    }
    Ok(())
}

/// Whether the answer to [`ask`], the `Choose` frame at `list`, keeps seat `a`'s permanent in `slot`
/// tapped: it is picked, or in a list of what untaps offered and not picked (CR 502.3).
fn kept<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    list: usize,
    a: usize,
    slot: usize,
) -> bool {
    let picked = choose::picked_slot(cx.g, list, slot);
    if !limit::untaps(cx, list) {
        return picked;
    }
    !picked && choose::object::member(cx.g, &cx.d.view(), list, a as u8, slot)
}

/// Stages the untap of every permanent that untaps in seat `a`'s untap step, but for those the
/// answer at `list` keeps tapped ([`kept`], CR 502.3); returns how many rows.
fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: usize,
    held: &Exerted,
    list: Option<usize>,
) -> Result<usize, StepError> {
    let bf = zone::battlefield(cx.layout_seats());
    let mut n = 0;
    let mut i = 0;
    let mut others = (0, 0);
    while let Some((o, st, base, _)) = entry(cx.g, bf, i) {
        i += 1;
        if st & status::TAPPED == 0 || st & status::PHASED_OUT != 0 {
            continue;
        }
        let ctl = chars::get(&cx.d.view(), usize::from(o.slot)).map_or(base, |e| e.controller());
        // CR 502.3, 611.3a: a permanent its controller's rule untaps in this step too.
        let goes = match usize::from(ctl) == a {
            true => {
                untaps(cx, held, o.slot)
                    && !list.is_some_and(|at| kept(cx, at, a, usize::from(o.slot)))
            }
            false => !of_types(cx, held.all, o.slot) && also_untaps(cx, &mut others, (ctl, o))?,
        };
        if goes {
            let ev = untap_event(cx.g, o);
            // CR 614.17c, 122.1d: no counter goes for an untap that can't happen.
            if ev.kind == K::RemoveCounters as u8
                && crate::stun::barred(cx.g, cx.d, &mut cx.env.derive, o.to_u32())
                    .map_err(|e| super::super::act_error(e.into(), StepError::Derive))?
            {
                continue;
            }
            stage(cx, n, ev)?;
            n += 1;
        }
    }
    Ok(n)
}
