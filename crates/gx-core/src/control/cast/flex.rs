//! `gx-core::control::cast::flex`: hybrid and Phyrexian mana pip side-list
//! choices and payment during casting (CR 107.4e, 107.4f, 118.3, 118.7e,
//! 118.7f, 118.13, 601.2b, 601.2f, 601.2h; issue #835).
//!
//! Ordinary spells have an empty side-list (`Program::has_flex_pips() == false`
//! or `flex_pips(card, face).is_empty()`) and never enter this path.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::{FlexPip, Pips, Spell};
use gx_state::event::emit::cast_as;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::Cause;
use gx_view::derive::Program;

use super::super::activate::{Met, try_potential_met};
use super::super::pay::{can_pay_life, life_loss_prohibited, spare_life};
use super::super::question::choice;
use super::super::question::packed::{Of, Price};
use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::origin::FLASHBACK;
use super::origin::spend::Spend;
use super::origin::top_permit::generic_wide;
use super::{FLAGS, PLAN, flag, total};
use crate::cost::{self, PipCost, WidePips};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::mana;

/// `CostPlan.life` (05-cost-plan.toml, offset 16): locked life payment (CR 119.4).
pub(super) const LIFE_AT: usize = PLAN + 16;
/// Packed 2-bit payment choices for up to 8 flex pips (`CostPlan.legs[0..2]`).
const CHOICES_AT: usize = PLAN + 22;
/// Cursor of flex pips already announced in `stage::ANNOUNCE` (`CostPlan.legs[2]`).
const IDX_AT: usize = PLAN + 24;
/// Maximum flex pips tracked in one `Cast` frame (8 x 2 bits = 16 bits).
const MAX_FLEX: usize = 8;

/// Optional side-list for the object currently in `slot` (empty for ordinary cards).
pub(super) fn slice<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn Program,
    slot: u16,
) -> &'p [FlexPip] {
    if !prog.has_flex_pips() {
        return &[];
    }
    let Some((card, face, as_)) = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map(|s| (s.card, s.face, s.cast_as))
    else {
        return &[];
    };
    // CR 708.4: a face-down spell has no mana cost, so no printed pip applies.
    // CR 118.9: a flashback at an explicit cost replaces the mana cost.
    if as_ == cast_as::FACE_DOWN
        || (as_ == FLASHBACK
            && gx_view::chars::casting_active(prog, card, face)
                .find(|c| c.flashback())
                .is_some_and(|c| c.flags & gx_prog::casting::flag::PRINTED == 0))
    {
        return &[];
    }
    prog.flex_pips(card, face)
}

/// Whether `stage::PROPOSE` must enter `stage::ANNOUNCE` for hybrid/Phyrexian
/// choices (CR 118.13, 601.2b). False for free casts (CR 118.9) and ordinary cards.
pub(super) fn wants_announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> bool {
    let prog = cx.env.derive.prog;
    if !cx.env.flex_pips || cx.read(f.at as usize + FLAGS, 1) as u8 & flag::FREE != 0 {
        return false;
    }
    !slice(cx.g, prog, o.slot).is_empty()
}

/// Index of the next unchosen flex pip during `stage::ANNOUNCE`, if any.
pub(super) fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<usize> {
    let prog = cx.env.derive.prog;
    if !cx.env.flex_pips || cx.read(f.at as usize + FLAGS, 1) as u8 & flag::FREE != 0 {
        return None;
    }
    let n = slice(cx.g, prog, o.slot).len().min(MAX_FLEX);
    let idx = cx.read(f.at as usize + IDX_AT, 1) as usize;
    (idx < n).then_some(idx)
}

/// What [`apply_chosen`] adds for the symbols still to be announced, each read as paid its first
/// way (CR 601.2b).
pub(super) fn unannounced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Pips {
    let mut out = [0; 8];
    if let Some(idx) = pending(cx, f, o) {
        let flex = slice(cx.g, cx.env.derive.prog, o.slot);
        for &pip in flex.iter().take(MAX_FLEX).skip(idx) {
            pip.apply(0, &mut out, &mut 0);
        }
    }
    out
}

/// The symbols still to be announced (CR 601.2b).
pub(super) fn to_come<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> &'e [FlexPip] {
    let prog = cx.env.derive.prog;
    let all = match pending(cx, f, o) {
        Some(idx) => slice(cx.g, prog, o.slot).get(idx..),
        None => None,
    };
    let all = all.unwrap_or(&[]);
    all.get(..MAX_FLEX).unwrap_or(all)
}

fn seat_life<G: EmitStore>(g: &mut G, seat: u8) -> i32 {
    g.regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, |s| s.life)
}

/// Lists the legal payment options for the pending flex pip (CR 118.13, 118.3).
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    o: ObjRef,
    spell: &Spell<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let Some(idx) = pending(cx, f, o) else {
        return Ok(());
    };
    let prog = cx.env.derive.prog;
    let Some(&pip) = slice(cx.g, prog, o.slot).get(idx) else {
        return Ok(());
    };
    let committed_life = i32::from(cx.read(f.at as usize + LIFE_AT, 2) as u16);
    let mut judge = Judge::of(cx, f, seat, o, spell, idx)?;
    let (mut can, mut legal, mut later) = (0u8, 0u8, 0u8);
    for opt in 0..pip.options() {
        // CR 118.3, 107.4f, 119.8: cannot pay 2 more life with fewer than 2
        // remaining life, or while the seat can't lose life. A mana ability
        // that is used first can give what is missing (CR 601.2g).
        if pip.is_life(opt) && !can_pay_life(cx, seat, committed_life + 2) {
            later |= u8::from(!life_loss_prohibited(cx, seat, 2)?) << opt;
            continue;
        }
        // CR 601.2b, 601.2h: a symbol is announced the way some completion of
        // the cast pays; an option none does would be rolled back at payment.
        can |= u8::from(judge.allows(opt)) << opt;
        legal |= 1 << opt;
    }
    let can = judge.searched(cx, (f, seat), (legal, later), can);
    // CR 601.2c, 601.2f: and one after which a target it needs can be paid for.
    let can = super::costmods::taxed::whole::announced::ways(cx, f, (o, spell), pip, can)?;
    for opt in (0..pip.options()).filter(|o| can >> o & 1 != 0) {
        if !sink.push(code(class::CHOOSE, u32::from(opt))) {
            return Ok(());
        }
    }
    Ok(())
}

/// Records the chosen option for the pending flex pip (CR 118.13).
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    o: ObjRef,
    action: u32,
) -> Result<(), StepError> {
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let idx = pending(cx, f, o).ok_or(StepError::OutOfRange)?;
    let prog = cx.env.derive.prog;
    let pip = *slice(cx.g, prog, o.slot)
        .get(idx)
        .ok_or(StepError::OutOfRange)?;
    let opt = u8::try_from(arg_of(action)).map_err(|_| StepError::OutOfRange)?;
    if opt >= pip.options() {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let committed_life = cx.read(at + LIFE_AT, 2) as u16;
    if pip.is_life(opt) {
        // The life itself can come first from a mana ability ([`list`]).
        if life_loss_prohibited(cx, seat, 2)? {
            return Err(StepError::OutOfRange);
        }
        cx.set(at + LIFE_AT, 2, u64::from(committed_life.saturating_add(2)))?;
    }
    let shift = 2 * idx;
    let prev = cx.read(at + CHOICES_AT, 2) as u16;
    let next = (prev & !(3u16 << shift)) | (u16::from(opt) << shift);
    cx.set(at + CHOICES_AT, 2, u64::from(next))?;
    cx.set(at + IDX_AT, 1, (idx + 1) as u64)
}

/// The one `flex-reduction-skipped` engine point site.
fn reductions_off() -> bool {
    gx_state::mutant::on("flex-reduction-skipped")
}

/// Engine point: the reductions skip a spell with hybrid or Phyrexian symbols
/// (CR 118.7e, 118.7f broken).
pub(super) fn reductions_skipped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    reductions_off() && !slice(cx.g, cx.env.derive.prog, o.slot).is_empty()
}

/// Locks `LIFE_AT` at stage `TOTAL` (CR 601.2f): the life the chosen
/// symbols cost. A free cast keeps what the frame holds (CR 118.9).
pub(super) fn lock_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    if cx.read(at + FLAGS, 1) as u8 & flag::FREE != 0 {
        return Ok(());
    }
    match apply_chosen(cx, f, o, &mut [0; 8]) {
        Some(life) => cx.set(at + LIFE_AT, 2, u64::from(life)),
        None => Ok(()),
    }
}

/// Expands the chosen flex pips into `base` (CR 118.7e, 118.7f) before
/// increases and reductions apply, and returns the life they cost; `None`
/// with no symbols. It writes nothing: a listing works out the total too.
pub(super) fn apply_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    base: &mut Pips,
) -> Option<u16> {
    let prog = cx.env.derive.prog;
    if !cx.env.flex_pips {
        return None;
    }
    let flex = slice(cx.g, prog, o.slot);
    if flex.is_empty() {
        return None;
    }
    let at = f.at as usize;
    let choices = cx.read(at + CHOICES_AT, 2) as u16;
    let mut life = 0u16;
    for (i, &pip) in flex.iter().take(MAX_FLEX).enumerate() {
        let opt = ((choices >> (2 * i)) & 3) as u8;
        // Engine point: every symbol is paid the first way (CR 118.13a broken).
        let opt = if gx_state::mutant::on("flex-choice-ignored") {
            0
        } else {
            opt
        };
        pip.apply(opt, base, &mut life);
    }
    Some(life)
}

/// The locked life the cast in frame `f` still owes for its symbols (CR 107.4f, 119.4).
pub(super) fn owed_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u16 {
    cx.read(f.at as usize + LIFE_AT, 2) as u16
}

/// Whether [`pay_life`] can pay what the frame owes.
pub(super) fn can_pay_owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> bool {
    let life = owed_life(cx, f);
    can_pay_life(cx, seat, i32::from(life))
}

/// Pays the locked Phyrexian life cost at stage `PAY` (CR 601.2h, 118.3,
/// 119.4). Returns `Ok(true)` immediately for ordinary cards (`life == 0`).
pub(super) fn pay_life<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    let life = owed_life(cx, f);
    if life == 0 {
        return Ok(true);
    }
    if !can_pay_life(cx, seat, i32::from(life)) {
        return Ok(false);
    }
    let b = cx.batch()?;
    let ev = Event::new(K::LoseLife, b)
        .with_seat(seat)
        .with_b(u32::from(life))
        .with_cause(Cause::Cost as u8);
    cx.emit_with(&ev, &[])?;
    Ok(true)
}

/// Shared read-only context for the bounded flex-pip payability search.
struct PayCx<'a> {
    cells: &'a mana::Supply,
    gen_only: u8,
    additional: &'a Pips,
    /// Further additional costs (kicker, modes, chosen), empty at a listing.
    more: &'a [Pips],
    inc: &'a Pips,
    red: &'a Pips,
    only: &'a Pips,
    admit: u128,
    /// A rule lets mana of any type pay this spell (CR 609.4b): the symbols a
    /// choice adds are paid with any mana, so each is generic in the total.
    any: Spend,
}

impl PayCx<'_> {
    /// Whether at least one legal assignment of `rest` (respecting `life`,
    /// CR 118.3) yields a total cost payable from `self.cells` (CR 107.4e,
    /// 107.4f, 118.7e, 118.7f). Zero allocations; callers cap at [`MAX_FLEX`].
    fn search(&self, base: &WidePips, rest: &[FlexPip], life: i32) -> bool {
        let Some((&pip, tail)) = rest.split_first() else {
            let (only, red) = if reductions_off() {
                (&[0; 8], &[0; 8])
            } else {
                (self.only, self.red)
            };
            let mut adds = [*self.additional; 4];
            for (a, m) in adds.iter_mut().skip(1).zip(self.more) {
                *a = *m;
            }
            let n = 1 + self.more.len().min(3);
            let Some(mut t) =
                cost::total_wide(base, adds.get(..n).unwrap_or(&adds), self.inc, (only, red))
            else {
                return false;
            };
            t = generic_wide(t, self.any);
            t.generic = t.generic.saturating_sub(u16::from(self.gen_only));
            return mana::pays(self.cells, &t, self.admit);
        };
        for opt in 0..pip.options() {
            if pip.is_life(opt) && life < 2 {
                continue;
            }
            let mut paid = 0u16;
            if let Some(next_base) = apply_wide(pip, opt, *base, &mut paid)
                && self.search(&next_base, tail, life - i32::from(paid))
            {
                return true;
            }
        }
        false
    }
}

/// Precomputed flex-pip context for `announce::x_max` (CR 107.4e, 107.4f,
/// 601.2b, 601.2f): holds the slice, spare life (CR 118.3, 119.4, 119.8), and
/// any-mana permit (CR 609.4b) once per binary search.
pub(super) struct XPay<'p> {
    flex: &'p [FlexPip],
    life: i32,
    any: Spend,
}

impl<'p> XPay<'p> {
    /// Returns `Some` when `cx.env.flex_pips` is enabled and stack object `o`
    /// has printed hybrid/Phyrexian pips to price in `x_max`; `None` for
    /// ordinary spells so `x_max` keeps its fast path unchanged.
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, 'p, J, L, G, C>,
        seat: u8,
        o: ObjRef,
    ) -> Result<Option<Self>, StepError> {
        if !cx.env.flex_pips {
            return Ok(None);
        }
        let prog = cx.env.derive.prog;
        let flex = slice(cx.g, prog, o.slot);
        if flex.is_empty() {
            return Ok(None);
        }
        let cap = flex.len().min(MAX_FLEX);
        let flex = flex.get(..cap).unwrap_or(flex);
        let have = seat_life(cx.g, seat);
        let life = spare_life(cx, seat, have);
        let any = match cx
            .g
            .regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| s.card)
        {
            Some(card) => super::origin::top_permit::spends(cx, seat, card)?
                .max(super::origin::exile_permit::paid_any(cx.g, o.slot)),
            None => Spend::No,
        };
        Ok(Some(Self { flex, life, any }))
    }

    /// Whether `base` (with candidate `X` already in its generic lane) plus
    /// `additional` and `more`, under `(inc, red)` and `self.flex`, can be
    /// paid from `(cells, gen_only, admit)` and `self.life`.
    pub(super) fn pays(
        &self,
        base: &WidePips,
        (cells, gen_only, admit): (&mana::Supply, u8, u128),
        (additional, more): (&Pips, &[Pips]),
        (inc, red, only): (&Pips, &Pips, &Pips),
    ) -> bool {
        let pay = PayCx {
            cells,
            gen_only,
            additional,
            more,
            inc,
            red,
            only,
            admit,
            any: self.any,
        };
        pay.search(base, self.flex, self.life)
    }
}

/// The payability read for one pending flex pip at the `Cast` frame's
/// announcement (CR 601.2b, 601.2h): the spell's cost with the symbols already
/// announced, so that an option is offered only while some assignment of the
/// symbols after it, with the rest of the cost, pays. `None` supply (free
/// casts never announce) offers every option.
struct Judge<'p> {
    cells: mana::Supply,
    gen_only: u8,
    admit: u128,
    base: WidePips,
    more: [Pips; 4],
    inc: Pips,
    red: Pips,
    only: Pips,
    life: i32,
    rest: &'p [FlexPip],
    pip: FlexPip,
    on: bool,
    /// Whether the count is sure ([`choice::counted`]).
    sure: bool,
    any: Spend,
}

impl<'p> Judge<'p> {
    fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, 'p, J, L, G, C>,
        f: FrameRef,
        seat: u8,
        o: ObjRef,
        spell: &Spell<'_>,
        idx: usize,
    ) -> Result<Judge<'p>, StepError> {
        let at = f.at as usize;
        let prog = cx.env.derive.prog;
        let flex = slice(cx.g, prog, o.slot);
        let cap = flex.len().min(MAX_FLEX);
        let (Some(&pip), Some(rest)) = (flex.get(idx), flex.get(idx + 1..cap)) else {
            return Err(StepError::OutOfRange);
        };
        let mut cells = mana::Supply::of([0; gx_state::event::mana::CELLS]);
        let mut met = Met::new();
        try_potential_met(cx, seat, &mut cells, &mut met, None)?;
        // The count does not add the life that a source takes to the life for a symbol.
        let life = |p: &FlexPip| (0..p.options()).any(|opt| p.is_life(opt));
        let sure = !flex.iter().any(life) && choice::counted(cx, f, &met)?;
        let admit = super::super::admit::admit(cx, f)?;
        let gen_only = super::convoke::frame_units(cx, f, seat, admit, &mut cells)?;
        let (inc, red, only) = super::costmods::before_targets(cx, (f, o), spell, false)?;
        let mut base = super::origin::base(cx, f, o, spell);
        // The reductions engine point breaks payment, not this filter.
        let on = base.is_some() && !reductions_off() && !choice::unfiltered();
        let mut b = base.take().unwrap_or([0; 8]);
        // The symbols announced so far, as stage `TOTAL` applies them.
        let choices = cx.read(at + CHOICES_AT, 2) as u16;
        let mut paid = 0u16;
        for (i, &p) in flex.iter().take(idx).enumerate() {
            p.apply(((choices >> (2 * i)) & 3) as u8, &mut b, &mut paid);
        }
        let fl = cx.read(at + FLAGS, 1) as u8;
        super::flash_for::add(cx.g, prog, o.slot, fl, &mut b);
        let tax = super::announce::command_tax(cx, f, o);
        // CR 107.3a: X once per `{X}` symbol.
        let x = cx.read(at + super::X_AT, 2) * u64::from(spell.x);
        let g = u16::try_from(u64::from(b[gx_prog::spell::GENERIC]) + u64::from(tax) + x)
            .unwrap_or(u16::MAX);
        let b = WidePips::with_generic(b, g);
        let addl = cx.read(at + super::ADDL_AT, 2) as u16;
        let kick_sum = super::kick::sum(cx.g, prog, o.slot, addl);
        let chosen = super::required_cost::pips(cx.g, prog, o.slot, addl);
        let more = super::modes::surcharge(cx.g, prog, spell, o).unwrap_or([0; 8]);
        let have = seat_life(cx.g, seat);
        let life = spare_life(cx, seat, have) - i32::from(paid);
        let any = match cx
            .g
            .regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| s.card)
        {
            Some(card) => super::origin::top_permit::spends(cx, seat, card)?
                .max(super::origin::exile_permit::paid_any(cx.g, o.slot)),
            None => Spend::No,
        };
        Ok(Self {
            cells,
            gen_only,
            admit,
            base: b,
            more: [spell.additional, kick_sum, more, chosen],
            inc,
            red,
            only,
            life,
            rest,
            pip,
            on,
            sure,
            any,
        })
    }

    /// Of the ways `legal` to pay the symbol, those after which the search says that the cast can still
    /// be paid for; for one it has no answer to what the count said, `can` (CR 107.4e, 107.4f, 601.2b,
    /// 601.2h). A way of `later` takes life that a mana ability has to give first: only the search
    /// says so. With none left the count's stay, or else all: a decision always has an answer.
    fn searched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (f, seat): (FrameRef, u8),
        (legal, later): (u8, u8),
        can: u8,
    ) -> u8 {
        if !self.on || self.sure || self.any.any() {
            return can;
        }
        let mut out = 0;
        for opt in (0..self.pip.options()).filter(|o| (legal | later) >> o & 1 != 0) {
            let said = choice::some_way(self.rest, &mut |more, life| {
                let mut paid = life;
                let base = apply_wide(self.pip, opt, self.base, &mut paid)?;
                let base = plus(base, more)?;
                let t = cost::total_wide(&base, &self.more, &self.inc, (&self.only, &self.red))?;
                let price = Price {
                    total: t.as_pips()?,
                    life: paid,
                };
                choice::pays(cx, seat, Of::Window(f), price)
            });
            out |= u8::from(said.unwrap_or(can >> opt & 1 != 0)) << opt;
        }
        match (out, can) {
            (0, 0) => legal,
            (0, _) => can,
            _ => out,
        }
    }

    fn allows(&mut self, opt: u8) -> bool {
        if !self.on {
            return true;
        }
        let mut paid = 0u16;
        let Some(next) = apply_wide(self.pip, opt, self.base, &mut paid) else {
            return false;
        };
        let pay = PayCx {
            cells: &self.cells,
            gen_only: self.gen_only,
            additional: &[0; 8],
            inc: &self.inc,
            red: &self.red,
            only: &self.only,
            admit: self.admit,
            more: &self.more,
            any: self.any,
        };
        pay.search(&next, self.rest, self.life - i32::from(paid))
    }
}

/// Whether `propose` must enter `ANNOUNCE` for modes, X, casting origin, or
/// flex pips (CR 601.2b, 107.4e, 107.4f).
pub(super) fn needs_announce<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> bool {
    spell.modes > 0
        || spell.x != 0
        || spell.gift
        || super::x_leg::announces(cx.g, cx.env.derive.prog, o.slot)
        || super::kick::has_kicker(cx.g, cx.env.derive.prog, o.slot)
        || super::origin::wants_announce(cx, f, o)
        || wants_announce(cx, f, o)
}

/// Listing payability check when `prog.has_flex_pips()` is true (ordinary
/// spells return `None` so callers keep the fast path unchanged).
pub(super) fn listing_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    cells: &mana::Supply,
    mods: (&Pips, &Pips, &Pips),
    command: bool,
) -> Option<bool> {
    listing_pays_granted(cx, seat, id, spell, cells, mods, (command, 0)).map(|(ok, _)| ok)
}

/// [`listing_pays`] with the ways to help that an effect gives the card, and beside it whether, where
/// it is not paid, more life alone would pay it.
pub(super) fn listing_pays_granted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    cells: &mana::Supply,
    (inc, red, only): (&Pips, &Pips, &Pips),
    (command, grants): (bool, u8),
) -> Option<(bool, bool)> {
    let prog = cx.env.derive.prog;
    if !cx.env.flex_pips {
        return None;
    }
    let flex = prog.flex_pips(card, face);
    if flex.is_empty() {
        return None;
    }
    let tax = if command {
        super::super::commander::tax(cx.g, slot)
    } else {
        0
    };
    let base = total::with_generic(spell.cost, tax);
    let admit = super::super::admit::listing_spell(cx, (card, face), None);
    let have = seat_life(cx.g, seat);
    let life = spare_life(cx, seat, have);
    let mut with_convoke;
    let tp = super::convoke::TapPay(card, face, prog.has_casting(), grants);
    let (supply, gen_only) = if tp.has(prog, true) {
        with_convoke = *cells;
        let g = super::convoke::units_without(
            cx,
            tp,
            (seat, admit),
            (Some(slot), None),
            &mut with_convoke,
        )
        .unwrap_or(0);
        (&with_convoke, g)
    } else {
        (cells, 0)
    };
    let any = super::origin::top_permit::spends(cx, seat, card)
        .unwrap_or(Spend::No)
        .max(super::origin::exile_permit::held_any(cx, seat, slot));
    let pay = PayCx {
        cells: supply,
        gen_only,
        additional: &spell.additional,
        more: &[],
        inc,
        red,
        only,
        admit,
        any,
    };
    let cap = flex.len().min(MAX_FLEX);
    let (base, flex) = (base.wide(), flex.get(..cap).unwrap_or(flex));
    let ok = pay.search(&base, flex, life);
    // CR 107.4f, 601.2g: life that a mana ability gives first pays for a symbol too.
    let first = !ok && life < 2 * MAX_FLEX as i32 && pay.search(&base, flex, i32::MAX);
    Some((ok, first))
}

/// Whether the search says that the printed cast can be paid for where the count finds no way to pay
/// its symbols (CR 107.4f, 601.2g): asked where life that a mana ability gives first would do
/// (`first`), or what one mana ability took could be used for another. `red`: what lowers the cost.
#[cold]
#[inline(never)]
pub(super) fn asked<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut super::Listing<MODS, FLEX>,
    (seat, slot, face): (u8, u16, u8),
    (spell, red): (&Spell<'_>, &Pips),
    first: bool,
) -> bool {
    let mut least = spell.cost;
    for (n, r) in least.iter_mut().zip(red) {
        *n = n.saturating_sub(*r);
    }
    (first || memo.worth(cx, &least)) && memo.asks(cx, (seat, slot, face), None)
}

/// Whether `cells`, with `gen_only` generic-only units, pays the printed cost
/// of `(card, face)` with each hybrid or Phyrexian symbol paid any way it may
/// (CR 107.4e, 107.4f): `convoke::kept` keeps the supply this spell can use.
pub(super) fn pays_printed(
    prog: &dyn Program,
    (card, face): (u16, u8),
    (cells, gen_only, admit): (&mana::Supply, u8, u128),
) -> bool {
    let Some(spell) = prog.spell(card, face) else {
        return false;
    };
    let (z, flex) = ([0; 8], prog.flex_pips(card, face));
    let pay = PayCx {
        cells,
        gen_only,
        additional: &spell.additional,
        more: &[],
        inc: &z,
        red: &z,
        only: &z,
        admit,
        any: Spend::No,
    };
    let cap = flex.len().min(MAX_FLEX);
    pay.search(
        &spell.cost.wide(),
        flex.get(..cap).unwrap_or(flex),
        i32::MAX,
    )
}

fn apply_wide(pip: FlexPip, opt: u8, base: WidePips, life: &mut u16) -> Option<WidePips> {
    let mut d: Pips = [0; 8];
    pip.apply(opt, &mut d, life);
    plus(base, &d)
}

/// `base` with `d` more.
fn plus(mut base: WidePips, d: &Pips) -> Option<WidePips> {
    for (x, &y) in base.typed.iter_mut().zip(d) {
        *x = x.saturating_add(y);
    }
    base.generic = base.generic.checked_add(u16::from(d[7]))?;
    Some(base)
}

/// Plain-path wrapper around [`listing_pays`] that also updates `memo.paid`.
pub(super) fn listing_plain<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut super::Listing<MODS, FLEX>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    red: &Pips,
    command: bool,
) -> Option<bool> {
    let (ok, first) = listing_pays_granted(
        cx,
        seat,
        id,
        spell,
        memo.supply(),
        (&[0; 8], red, &[0; 8]),
        (command, 0),
    )?;
    let ok = ok || asked(cx, memo, (seat, id.0, id.2), (spell, red), first);
    memo.helped |= ok;
    if !command {
        memo.note_paid(id.1, id.2, ok);
    }
    Some(ok)
}
