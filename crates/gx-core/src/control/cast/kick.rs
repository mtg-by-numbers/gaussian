//! `gx-core::control::cast::kick`: optional additional kicker and multikicker
//! costs announced at CR 601.2b, priced at 601.2f, and stored in `cast_flags`
//! bits 0 to 9 (CR 702.33a-f, 118.8b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::casting::{self, Casting};
use gx_prog::spell::{Leg, Pips, Spell};
use gx_state::event::{EmitStore, Event, EventKind, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::Program;

use super::super::activate::{Met, pays_again, try_potential_met};
use super::super::question::ask::Announced;
use super::super::question::packed::{Of, Price};
use super::super::{Ctx, Flow, FrameRef, GameStore, StepError, question, real};
use super::{
    ADDL_AT, CURSOR, FLAGS, MODES, PART, announce, ask, costmods, flag, flex, modes, origin,
    required_cost, total,
};
use crate::legal::{Sink, class, code};
use crate::{cost, mana};

/// Outcome of answering a stage-1 kick decision.
pub(super) enum Answer {
    /// Stage 1 is not currently asking a kicker cost.
    NotKick,
    /// The caster declined (chose 0); no `StackWord` change is needed.
    Declined,
    /// The caster paid a kicker or multikicker; write these bits via `StackWord`.
    Paid(u16),
    /// The caster paid an entwine cost (CR 702.42a); write all-modes word via `StackWord`.
    Entwined(u32),
}

/// What the word of the spell in `slot` says of its optional costs (CR 601.2b).
pub(super) fn said<G: EmitStore>(g: &mut G, slot: u16) -> u16 {
    let s = g.regions().slots.get(usize::from(slot));
    s.map_or(0, |s| s.cast_flags)
}

/// Writes that the optional costs `bits` of the spell `o` are announced, as an optional cost by itself is.
pub(super) fn say<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    bits: u16,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(EventKind::StackWord, b)
        .with_a(o.to_u32())
        .with_b(bits.into())
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1));
    cx.emit_with(&ev, &[]).map(|_| ())
}

/// Whether the face of `slot` has any kicker or multikicker record.
/// Fast path: one `has_casting` check when the program has no casting records.
pub(super) fn has_kicker<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16) -> bool {
    if !prog.has_casting() {
        return false;
    }
    let Some((card, face)) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))
    else {
        return false;
    };
    chars::casting_active(prog, card, face).any(|c| c.is_kick())
}

/// The `idx`-th kicker or multikicker record of `slot`'s face, if any.
/// Single kicker costs occupy indices 0 and 1 (CR 702.33b).
pub(super) fn at<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
    idx: usize,
) -> Option<Casting> {
    if !prog.has_casting() {
        return None;
    }
    let (card, face) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))?;
    let rec = chars::casting_active(prog, card, face)
        .filter(|c| c.is_kick())
        .nth(idx)?;
    if rec.kicker() && idx >= 2 {
        return None;
    }
    Some(*rec)
}

/// Sum of the kicker / multikicker pips chosen in `addl` (bits 0..=9).
/// Zero immediately when `addl == 0` or the program has no casting records.
pub(super) fn sum<G: EmitStore>(g: &mut G, prog: &dyn Program, slot: u16, addl: u16) -> Pips {
    let mut out = [0u8; 8];
    if addl == 0 || !prog.has_casting() {
        return out;
    }
    let Some((card, face)) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face))
    else {
        return out;
    };
    for (i, c) in chars::casting_active(prog, card, face)
        .filter(|c| c.is_kick())
        .enumerate()
    {
        if c.kicker() && i < 2 && addl & casting::kick::bit(i) != 0 {
            add_pips(&mut out, &c.pips, 1);
        } else if c.multikicker() {
            let n = casting::kick::multi_count(addl);
            if n > 0 {
                // Engine point (CR 702.33c): wrong, multikicker is charged once
                // however many times it is paid.
                let times = if gx_state::mutant::on("multikicker-charged-once") {
                    1
                } else {
                    n
                };
                add_pips(&mut out, &c.pips, times);
            }
        }
    }
    out
}

/// Advances stage `ANNOUNCE` through kicker records from `CURSOR`, skipping
/// any unaffordable option (CR 601.2b, 601.2f). When an affordable option is
/// found, poses a `Choose` decision; when none remain, sets `PART = 1` and
/// resets `CURSOR = 0`.
#[inline(never)]
pub(super) fn advance<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<Option<Flow>, StepError> {
    let prog = cx.env.derive.prog;
    if !has_kicker(cx.g, prog, o.slot) {
        return Ok(None);
    }
    let at_off = f.at as usize;
    let start = cx.read(at_off + CURSOR, 1) as usize;
    let mut i = start;
    // 702.33g, F24: no kick leads to a kicked-only target with no candidate.
    let pay = if announce::kick_dead_end(cx, spell, o, seat, true)? {
        None
    } else {
        Pay::build(cx, f, seat, spell, (o, true))?
    };
    while let Some(rec) = at(cx.g, prog, o.slot, i) {
        let offer = match pay.as_ref() {
            Some(p) => most(cx, (f, seat), (o, spell), &rec, p)? >= 1,
            None => false,
        };
        if offer {
            if i != start {
                cx.set(at_off + CURSOR, 1, i as u64)?;
            }
            return Ok(Some(ask(seat)));
        }
        i += 1;
    }
    let prev = cx.read(at_off + ADDL_AT, 2) as u16;
    if casting::kick::total(prev) == 0 && announce::kick_dead_end(cx, spell, o, seat, false)? {
        return super::abandon(cx, f).map(Some);
    }
    cx.set(at_off + PART, 1, 1)?;
    if start != 0 {
        cx.set(at_off + CURSOR, 1, 0)?;
    }
    Ok(None)
}

fn dead_end_v<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell, seat): (ObjRef, &Spell<'_>, u8),
    (idx, v): (usize, u32),
) -> Result<bool, StepError> {
    let prev = cx.read(f.at as usize + ADDL_AT, 2) as u16;
    if v == 0
        && (casting::kick::total(prev) != 0
            || at(cx.g, cx.env.derive.prog, o.slot, idx + 1).is_some())
    {
        return Ok(false);
    }
    announce::kick_dead_end(cx, spell, o, seat, v > 0)
}

/// Lists options for a pending kick decision (CR 601.2b, 702.33a-c).
/// Returns `true` when stage 1 is currently asking a kicker cost.
#[inline(never)]
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    spell: &Spell<'_>,
    o: ObjRef,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let at_off = f.at as usize;
    if cx.read(at_off + PART, 1) != 0 {
        return Ok(false);
    }
    let idx = cx.read(at_off + CURSOR, 1) as usize;
    let Some(rec) = at(cx.g, cx.env.derive.prog, o.slot, idx) else {
        return Ok(false);
    };
    let Some(p) = Pay::build(cx, f, seat, spell, (o, true))? else {
        return Ok(true);
    };
    // The answer refuses a kick that strands the target stage (F24), so the list
    // offers none (CR 601.2b, 601.2c).
    let hi = if announce::kick_dead_end(cx, spell, o, seat, true)? {
        0
    } else {
        u32::from(most(cx, (f, seat), (o, spell), &rec, &p)?)
    };
    let lo = u32::from(dead_end_v(cx, f, (o, spell, seat), (idx, 0))?);
    for v in lo..=hi.min(crate::legal::LIST as u32) {
        if !sink.push(code(class::CHOOSE, v)) {
            return Ok(true);
        }
    }
    Ok(true)
}

/// Validates and records the caster's answer to a pending kick decision.
#[inline(never)]
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    spell: &Spell<'_>,
    o: ObjRef,
    v: u32,
) -> Result<Answer, StepError> {
    let at_off = f.at as usize;
    if cx.read(at_off + PART, 1) != 0 {
        return Ok(Answer::NotKick);
    }
    let idx = cx.read(at_off + CURSOR, 1) as usize;
    let Some(rec) = at(cx.g, cx.env.derive.prog, o.slot, idx) else {
        return Ok(Answer::NotKick);
    };
    if dead_end_v(cx, f, (o, spell, seat), (idx, v))? {
        return Err(StepError::OutOfRange);
    }
    let pay = Pay::build(cx, f, seat, spell, (o, true))?.ok_or(StepError::OutOfRange)?;
    let prev = cx.read(at_off + ADDL_AT, 2) as u16;
    let next = if rec.multikicker() {
        let max = u32::from(most(cx, (f, seat), (o, spell), &rec, &pay)?);
        if v > max {
            return Err(StepError::OutOfRange);
        }
        casting::kick::with_multi(prev, v as u8)
    } else {
        if v > 1 || (v == 1 && most(cx, (f, seat), (o, spell), &rec, &pay)? == 0) {
            return Err(StepError::OutOfRange);
        }
        // Engine point (CR 118.8b): a kicker that can be paid is paid, however
        // the caster answers.
        let forced = v == 0
            && gx_state::mutant::on("kicker-paid-unasked")
            && can_pay_single(cx, seat, o, spell, &rec, &pay)?;
        if v == 1 || forced {
            kept(prev) | casting::kick::bit(idx)
        } else {
            prev
        }
    };
    if next != prev && rec.entwine() {
        // CR 702.42a: paying entwine chooses all modes and skips mode selection,
        // without setting `cast_flags` kick bits (CR 702.33d).
        let all = modes::all_modes(spell);
        let first = modes::first_target(cx.env.derive.prog, spell, all);
        // Engine point `entwine-unpaid` (CR 702.42a): wrong, the entwine cost
        // is never charged.
        let paid = if gx_state::mutant::on("entwine-unpaid") {
            prev
        } else {
            next
        };
        cx.set(at_off + ADDL_AT, 2, u64::from(paid))?;
        cx.set(at_off + MODES, 4, u64::from(all))?;
        cx.set(at_off + PART, 1, 2)?;
        cx.set(at_off + CURSOR, 1, first as u64)?;
        return Ok(Answer::Entwined(all));
    }
    cx.set(at_off + CURSOR, 1, (idx + 1) as u64)?;
    if next != prev {
        cx.set(at_off + ADDL_AT, 2, u64::from(next))?;
        Ok(Answer::Paid(next))
    } else {
        Ok(Answer::Declined)
    }
}

/// The most times `rec` can be paid, with what the targets then add (CR 601.2f, 702.33a, 702.33c) and with the
/// creature that may be tapped for a cast with harmonize (CR 702.180a).
fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    (o, spell): (ObjRef, &Spell<'_>),
    rec: &Casting,
    p: &Pay,
) -> Result<u8, StepError> {
    let bare = most_now(cx, (f, seat), (o, spell), rec, p)?;
    // Engine point (CR 702.180a, wrong): no creature is counted as an optional cost is announced.
    if gx_state::mutant::on("harmonize-kicker-ignores-tap") {
        return Ok(bare);
    }
    let ask = |cx: &mut Ctx<'_, '_, J, L, G, C>| match Pay::build(cx, f, seat, spell, (o, true))? {
        Some(p) => most_now(cx, (f, seat), (o, spell), rec, &p),
        None => Ok(0),
    };
    origin::harmonize::with_each(cx, f, bare, ask, u8::max)
}

/// [`most`] as the board is.
fn most_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    (o, spell): (ObjRef, &Spell<'_>),
    rec: &Casting,
    p: &Pay,
) -> Result<u8, StepError> {
    let n = if rec.multikicker() {
        let n = p.max_kicks(cx, seat, rec.pips)?;
        super::run::kicks(cx, (o, seat), spell, n)?
    } else {
        u8::from(can_pay_single(cx, seat, o, spell, rec, p)?)
    };
    costmods::taxed::whole::announced::optional::kicks(cx, f, (o, spell), rec, n)
}

/// The part that is no mana of the optional cost chosen in `addl`, if one has such a part (CR 702.33a,
/// 601.2h).
pub(super) fn leg<G: EmitStore>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
    addl: u16,
) -> Option<Leg> {
    let chosen = |i: &usize| addl & casting::kick::bit(*i) != 0;
    let mut legs = (0..2).filter(chosen).filter_map(|i| at(g, prog, slot, i));
    legs.find(|r| r.alt.kind != 0).map(|r| r.alt)
}

/// Whether `rec` has a part that is no mana. Engine point (CR 118.3): wrong, no one looks at it.
fn has_part(rec: &Casting) -> bool {
    rec.alt.kind != 0 && !gx_state::mutant::on("kick-sacrifice-unchecked")
}

/// Whether a single kicker or entwine record `rec` is affordable and (for
/// entwine, CR 702.42a, 601.2c) all modes have legal targets.
fn can_pay_single<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
    spell: &Spell<'_>,
    rec: &Casting,
    p: &Pay,
) -> Result<bool, StepError> {
    if super::convoke::helped(&rec.alt) != 0 {
        return helped(cx, (seat, o, spell), rec, p.f);
    }
    // The wrong engine (scoped point `KickerAskedByOneWalk`) looks once.
    let paid = if gx_state::mutant::on("kicker-asked-by-one-walk") {
        p.pays_extra(rec.pips)
    } else {
        p.pays_total(cx, seat, rec.pips)?
    };
    let modes = !rec.entwine() || modes::all_feasible(cx, cx.env.derive.prog, spell, o.slot, seat)?;
    if !paid || !modes || !has_part(rec) {
        return Ok(paid && modes);
    }
    if !origin::given::room(cx, p.f, (o, seat), &rec.alt)? {
        return Ok(false);
    }
    // One optional cost of a face has such a part (`gx-compile::casting::kick`).
    let i = (0..2).find(|&i| at(cx.g, cx.env.derive.prog, o.slot, i).is_some_and(|r| has_part(&r)));
    let chosen = casting::kick::bit(i.unwrap_or(0));
    required_cost::together(cx, (p.f, seat, o), (&rec.alt, chosen), (p, &rec.pips))
}

/// Whether the kicker `rec`, which permanents may be tapped to help to pay for (CR 701.67a), can be paid in
/// frame `f`: they help only once it is announced, so the cost is asked about with it announced.
#[cold]
#[inline(never)]
fn helped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, o, spell): (u8, ObjRef, &Spell<'_>),
    rec: &Casting,
    f: FrameRef,
) -> Result<bool, StepError> {
    let i = (0..2).find(|&i| at(cx.g, cx.env.derive.prog, o.slot, i) == Some(*rec));
    let (addl, bit) = (f.at as usize + ADDL_AT, casting::kick::bit(i.unwrap_or(0)));
    real::within(cx, |cx| {
        let now = cx.read(addl, 2);
        cx.set(addl, 2, now | u64::from(bit))?;
        let Some(p) = Pay::build(cx, f, seat, spell, (o, true))? else {
            return Ok(false);
        };
        let said = p.searched(cx, seat, &[0; 8]);
        Ok(said.unwrap_or_else(|| p.pays_extra([0; 8])))
    })
}

/// Read-only pricing context for kicker payability (CR 601.2f).
pub(super) struct Pay {
    base: Pips,
    additional: Pips,
    prior: Pips,
    inc: Pips,
    red: Pips,
    only: Pips,
    /// What the way of a cost choice that is asked about takes off ([`Self::less`]).
    cut: Pips,
    cells: mana::Supply,
    gen_only: u8,
    admit: u128,
    f: FrameRef,
    /// The modifiers of a spell with `{X}` where they differ with X (CR 601.2c), and its `{X}`.
    by_x: Option<(costmods::by_x::ByX, u8)>,
}

impl Pay {
    /// The price of the cast in frame `f`; `kicked`: with the targets a kicker paid next may add
    /// (CR 702.33g).
    pub(super) fn build<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        seat: u8,
        spell: &Spell<'_>,
        (o, kicked): (ObjRef, bool),
    ) -> Result<Option<Self>, StepError> {
        let at_off = f.at as usize;
        let fl = cx.read(at_off + FLAGS, 1) as u8;
        let free = fl & flag::FREE != 0;
        let base = if free {
            [0; 8]
        } else {
            let Some(b) = origin::base(cx, f, o, spell) else {
                return Ok(None);
            };
            b
        };
        let tax = announce::command_tax(cx, f, o);
        let base = total::with_generic(base, tax);
        let addl = cx.read(at_off + ADDL_AT, 2) as u16;
        let prior = sum(cx.g, cx.env.derive.prog, o.slot, addl);
        let by_x = if origin::pays_no_x(cx, f, o.slot, fl) {
            None
        } else {
            costmods::by_x::by_x(cx, (f, o), spell, kicked)?.map(|b| (b, spell.x))
        };
        let (inc, red, only) = match &by_x {
            Some((b, _)) => b.at(0),
            None => costmods::before_targets(cx, (f, o), spell, kicked)?,
        };
        cx.pull(gx_view::derive::ViewId::SbaCand)?;
        let mut cells = super::super::activate::try_potential(cx, seat)?;
        let admit = super::super::admit::admit(cx, f)?;
        let gen_only = super::convoke::frame_units(cx, f, seat, admit, &mut cells)?;
        Ok(Some(Self {
            base,
            additional: spell.additional,
            prior,
            inc,
            red,
            only,
            cut: [0; 8],
            cells,
            gen_only,
            admit,
            f,
            by_x,
        }))
    }

    /// Takes `cut` off the total from now on, and nothing that was taken off before (CR 601.2f).
    pub(super) fn less(&mut self, cut: Pips) {
        self.cut = cut;
    }

    /// The total with `kicks`, the coloured-only reductions taken first.
    fn total(&self, kicks: Pips) -> Pips {
        let add = [self.additional, kicks];
        let mut red = self.red;
        required_cost::add(&mut red, &self.cut);
        if self.only == [0; 8] {
            cost::total(&self.base, &add, &self.inc, &red)
        } else {
            cost::total_with_only(&self.base, &add, &self.inc, (&self.only, &red))
        }
    }

    pub(super) fn pays_extra(&self, extra: Pips) -> bool {
        let Some(kicks) = checked_add_times(&self.prior, &extra, 1) else {
            return false;
        };
        let t = mana::any::helped(&self.total(kicks), self.gen_only, self.admit);
        mana::pays(&self.cells, &t, self.admit)
    }

    /// Whether the payer can pay the total with `extra` more, asked as the listing asks
    /// it (CR 601.2g, 605.3a): by the walk for every payment, else by one for this
    /// payment alone (`activate::pays_again`), where a source chooses otherwise.
    /// Then the payment judge is asked, as the listing asks it (#6704).
    /// Without them a listed cast is sent the other way, which may be unpayable.
    pub(super) fn pays_total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        extra: Pips,
    ) -> Result<bool, StepError> {
        self.pays_with(cx, seat, extra, None)
    }

    /// [`Self::pays_total`] with what `judge` has read; without one it is made where it is asked, so
    /// that a step that does not ask makes no room for it on its stack.
    fn pays_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        extra: Pips,
        mut judge: Option<&mut Announced>,
    ) -> Result<bool, StepError> {
        let o = super::obj(cx, self.f);
        // CR 107.4e, 601.2b: the walks leave out the symbols that are announced after this. Engine point: wrong,
        // no one looks at them.
        if !flex::to_come(cx, self.f, o).is_empty()
            && !gx_state::mutant::on("symbols-to-come-unread")
            && let Some(said) = self.searched(cx, seat, &extra)
        {
            return Ok(said);
        }
        // The wrong engine (scoped point `AltAskedByOneWalk`) stops at the first walk.
        if self.pays_at_some_x(extra) {
            return Ok(true);
        }
        if gx_state::mutant::on("alt-asked-by-one-walk") {
            return Ok(false);
        }
        for at in self.each() {
            if at.pays_by_again(cx, seat, extra, judge.as_deref_mut())? {
                return Ok(true);
            }
        }
        Ok(self.listed_by_search(cx, seat, extra))
    }

    /// Whether the payment search pays the cost with `extra` more where the judge does not know (CR 601.2g, 119.4):
    /// the listing asked it there too.
    #[cold]
    #[inline(never)]
    fn listed_by_search<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        extra: Pips,
    ) -> bool {
        // Engine point (wrong): the judge's doubt gives the cast up.
        if question::ask::knows_of_no_discard() || gx_state::mutant::on("announced-search-unasked")
        {
            return false;
        }
        let total = checked_add_times(&self.prior, &extra, 1).map(|kicks| self.total(kicks));
        let no = total.filter(|_| self.by_x.is_none()).is_some_and(|t| {
            question::ask::refuses(cx, (self.f, seat), (t, self.admit)).is_some_and(|no| no(t))
        });
        !no && self.searched(cx, seat, &extra) == Some(true)
    }

    #[cold]
    #[inline(never)]
    fn pays_by_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        extra: Pips,
        judge: Option<&mut Announced>,
    ) -> Result<bool, StepError> {
        let Some(kicks) = checked_add_times(&self.prior, &extra, 1) else {
            return Ok(false);
        };
        let t = mana::any::helped(&self.total(kicks), self.gen_only, self.admit);
        let t = t.saturating_pips();
        let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
        let mut met = Met::new();
        try_potential_met(cx, seat, &mut s, &mut met, None)?;
        if met.walks_again() && pays_again(cx, (seat, [None::<u16>, None]), (&t, self.admit), &met)?
        {
            return Ok(true);
        }
        let total = self.total(kicks);
        Ok(match judge {
            Some(judge) => judge.pays(cx, total),
            None => question::ask::announced(cx, (self.f, seat), (total, self.admit)),
        })
    }

    /// Whether the payment judge finds a way to pay all of the cost with no more kicks, its other
    /// part included (CR 601.2g, 601.2h).
    #[cold]
    pub(super) fn judged<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> bool {
        let t = (self.total(self.prior), self.admit);
        question::ask::announced(cx, (self.f, seat), t)
    }

    /// What the payment search says of the cost with `extra` more, as the frame has its other part;
    /// `None`: not known.
    #[cold]
    pub(super) fn searched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        extra: &Pips,
    ) -> Option<bool> {
        let o = super::obj(cx, self.f);
        let (symbols, mut known) = (flex::to_come(cx, self.f, o), true);
        for at in self.each() {
            let said = question::choice::some_way(symbols, &mut |more, life| {
                let kicks = checked_add_times(&self.prior, extra, 1);
                let total = at.total(checked_add_times(&kicks?, more, 1)?);
                question::choice::pays(cx, seat, Of::Window(self.f), Price { total, life })
            });
            match said {
                Some(true) => return said,
                Some(false) => {}
                None => known = false,
            }
        }
        known.then_some(false)
    }

    /// [`Self::pays_extra`], for a spell with `{X}` whose modifiers differ with X at some allowed X
    /// (CR 601.2b, 601.2c, 601.2f).
    fn pays_at_some_x(&self, extra: Pips) -> bool {
        self.by_x.is_none() && self.pays_extra(extra)
            || self.by_x.is_some() && self.each().any(|at| at.pays_extra(extra))
    }

    /// This at each allowed X where the modifiers differ with X, else this alone.
    fn each(&self) -> impl Iterator<Item = Self> {
        let xs = self.by_x.iter().flat_map(move |(by, per)| {
            by.each().map(move |x| {
                let (inc, red, only) = by.at(x);
                Self {
                    base: total::with_generic(self.base, x.saturating_mul(*per)),
                    inc,
                    red,
                    only,
                    admit: by.admit(x.into(), self.admit),
                    by_x: None,
                    ..*self
                }
            })
        });
        let one = self.by_x.is_none().then_some(Self {
            by_x: None,
            ..*self
        });
        xs.chain(one)
    }

    fn pays_times(&self, step: Pips, n: u8) -> bool {
        let Some(kicks) = checked_add_times(&self.prior, &step, n) else {
            return false;
        };
        let t = mana::any::helped(&self.total(kicks), self.gen_only, self.admit);
        mana::pays(&self.cells, &t, self.admit)
    }

    /// The most times the payer can pay a multikicker's `step` (CR 702.33c, 601.2b):
    /// what the walk for every payment covers, then one more at a time while a walk
    /// for that payment alone does ([`Self::pays_total`]). Out of line for what the judge has read.
    #[inline(never)]
    fn max_kicks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        step: Pips,
    ) -> Result<u8, StepError> {
        let mut n = self.max_multi(step);
        // The wrong engine (scoped point `MultikickerAskedByOneWalk`) looks once.
        if gx_state::mutant::on("multikicker-asked-by-one-walk") {
            return Ok(n);
        }
        let cap = lane_cap(&self.base, &self.additional, &self.prior, &step);
        let mut judge = Announced::new((self.f, seat), self.admit, false);
        while n < cap {
            let Some(extra) = checked_add_times(&[0; 8], &step, n + 1) else {
                break;
            };
            if !self.pays_with(cx, seat, extra, Some(&mut judge))? {
                break;
            }
            n += 1;
        }
        Ok(n)
    }

    fn max_multi(&self, step: Pips) -> u8 {
        let per = step
            .iter()
            .fold(0u32, |a, &p| a.saturating_add(u32::from(p)));
        let cap = lane_cap(&self.base, &self.additional, &self.prior, &step);
        let removed = self
            .red
            .iter()
            .chain(self.only.iter().take(5))
            .fold(0u32, |a, &r| a.saturating_add(u32::from(r)));
        let budget = self
            .cells
            .units()
            .saturating_add(u32::from(self.gen_only))
            .saturating_add(removed);
        let mut hi = budget
            .checked_div(per)
            .map_or(cap, |q| q.min(u32::from(cap)) as u8);
        let mut lo = 0u8;
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if self.pays_times(step, mid) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        lo
    }
}

fn add_pips(dst: &mut Pips, src: &Pips, times: u8) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = d.saturating_add(s.saturating_mul(times));
    }
}

fn checked_add_times(base: &Pips, step: &Pips, times: u8) -> Option<Pips> {
    let mut out = *base;
    for (d, &s) in out.iter_mut().zip(step.iter()) {
        let prod = s.checked_mul(times)?;
        *d = d.checked_add(prod)?;
    }
    Some(out)
}

/// `spell` as it is cast kicked, if it then asks for less than unkicked: a target of the unkicked spell alone goes, or
/// "any number" of modes is none (CR 107.1c, 601.2c, 702.33d, 702.33g).
pub(super) fn easier<'a>(prog: &dyn Program, spell: &Spell<'a>) -> Option<Spell<'a>> {
    super::modes::several::modeless_kicked(prog, spell)
        .or_else(|| announce::has_unkicked_only(spell).then_some(*spell))
}

/// Whether a card in a hand or a commander, whose unkicked cast failed, can still be cast kicked ([`easier`]; CR
/// 702.33d, 601.2b, 601.2c, 601.2f). From elsewhere `origin::printed_testable_for` asks it with the cast.
#[cold]
#[inline(never)]
pub(super) fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, in_hand): (u16, bool),
    face: u8,
    memo: &mut super::Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let command = !in_hand && super::super::commander::from_command(cx.g, seat, slot);
    let Some(mut base) = (in_hand || command)
        .then(|| prog.spell(card, face))
        .flatten()
        .and_then(|s| easier(prog, &s))
    else {
        return Ok(false);
    };
    let printed = prog.face(card, face);
    if printed.no_cost || printed.types & super::UNCASTABLE != 0 {
        return Ok(false);
    }
    if command {
        base.cost = total::with_generic(base.cost, super::super::commander::tax(cx.g, slot));
    }
    any_paid(cx, seat, (slot, card, face), &base, memo, (true, 2))
}

/// Whether `base`, cast as `branch` says, can be cast with one of its kickers paid (CR 702.33b, 702.33d,
/// 601.2f).
#[cold]
#[inline(never)]
pub(super) fn any_paid<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    base: &Spell<'_>,
    memo: &mut super::Listing<MODS, FLEX>,
    branch: (bool, u8),
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let incarnation =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.incarnation);
    let obj = ObjRef { slot, incarnation };
    let (mut kicks, mut n) = ([Casting::NONE; 2], 0usize);
    for c in chars::casting_active(prog, card, face).filter(|c| c.is_kick()) {
        if let Some(dst) = kicks.get_mut(n) {
            (*dst, n) = (*c, n + 1);
        }
    }
    let (saved, mut ok) = (memo.save_paid(), false);
    for rec in kicks.iter().take(n) {
        let Some(additional) = checked_add_times(&base.additional, &rec.pips, 1) else {
            continue;
        };
        let ks = Spell {
            additional,
            ..*base
        };
        if (!has_part(rec) || required_cost::leg_payable(cx, obj, seat, &rec.alt)?)
            && origin::testable_from(cx, seat, (slot, card, face), &ks, memo, branch)?
        {
            ok = true;
            break;
        }
    }
    memo.restore_paid(saved);
    Ok(ok)
}

fn lane_cap(base: &Pips, add: &Pips, prior: &Pips, step: &Pips) -> u8 {
    let mut cap = u8::MAX;
    for (((&b, &a), &p), &s) in base
        .iter()
        .zip(add.iter())
        .zip(prior.iter())
        .zip(step.iter())
    {
        let used = b.saturating_add(a).saturating_add(p);
        if let Some(q) = (u8::MAX - used).checked_div(s) {
            cap = cap.min(q);
        }
    }
    cap
}

/// The kick bits an answer keeps. Engine point (CR 702.33b): wrong, the
/// costs are "and/or" read as "or": paying a later kicker drops an earlier one.
#[inline]
fn kept(prev: u16) -> u16 {
    if gx_state::mutant::on("kickers-one-or-the-other") {
        0
    } else {
        prev
    }
}
