//! `gx-core::exec` payments an instruction makes (CR 118.12, 608.2c): `PAY_COST`, and where the choice it asks for goes.
//!
//! "You may pay [cost]. If you do, ..." is two ops over one result
//! register `rK` (`gx-compile` `routine::pay`): the **ask** op (`index`
//! below 16, or 32 and up when the payment is not optional) and the **pay**
//! op (`index` 16 and up); the low bits of `index` number the payment in its
//! routine (`j`, 0 or 1). The `max` of the `Choose` the op raises says which
//! of the three it is: 0 asks (optional), 1 pays (the pay op, when `rK`
//! says yes), 2 pays without asking (a payment that is not optional, CR
//! 118.12).
//!
//! A payment by another player (`Effect::PayBy`) sets [`PAY_PAYER`] (128) on
//! both ops, with the register holding the payer's seat in `index`'s high
//! byte: that seat is asked and pays (CR 118.12).
//!
//! A payment of `{X}` (an `X_MANA` leg in the entry, CR 107.3a, 118.12: "unless
//! its controller pays {X}") pays the X the resolving object announced, the
//! `ctx.x` of the routine ([`resolving_x`]): [`pay_resolve`] adds it to the
//! generic part for the readiness test, and the cost-only frame carries it in
//! its `x` field, which its total adds as an activation's X is.
//!
//! An any-amount payment (`PAY_ANY` on the ask, with `PAY_SCALE`; CR 107.1b)
//! is asked as one pick of a number: [`pay_resolve`] finds the most units the
//! payer can pay now (the cost-only readiness test, by bisection) and poses
//! an `OPTION` choice of `0..=most` that delivers the number into the
//! scale's register; the pay op then pays the cost that many times (an
//! unpaid 0 leaves `rK` 0). No yes or no is asked per unit.
//!
//! "One or more" ([`PAY_SOME`]) is the same pick from 1, with `DONE` to pay
//! nothing (CR 107.14, 118.12).
//!
//! A payment of `{X}` picked as it is paid (CR 107.3f; `PAY_ANY` with an
//! `X_MANA` leg) is the same pick of a number, one more than the X: 0 declines,
//! 1 pays the rest of the cost with X 0. The pay op then pays X as that number
//! less one, through the cost-only frame's `x` field. So is evidence X ([`evidence_x`], CR 701.59a), whose
//! leg is read with that X ([`scale_legs`]).
//!
//! The ask's `PAY_UNLESS` bit (64) rides in `min` bit 4 of the `Choose` and
//! lands in the frame's `ckind` as `choose::UNLESS` (`choose::is_unless`).
//!
//! 1. Ask: [`Exec::pay_step`] zeroes `rK` and stops the run with
//!    [`ExecError::Choose`] of kind `PAY` (`max` 0). The `Resolve` frame
//!    ([`pay_resolve`]) suspends at the next op and looks up the payment's
//!    cost entry, [`entry_key`]` = routine | j << 15`, through
//!    `Program::cost_ability`. A cost the payer cannot pay now is not
//!    paid (CR 118.12): `rK` stays 0 and the routine runs on. Otherwise
//!    a `PAY` `Choose` frame asks yes or no (`control::choose::pay`), whose
//!    answer lands in `rK`; a seat that left first leaves 0 (CR 800.4a). A
//!    **must** payment (the ask's index carries `PAY_MUST`, `max` 2) poses no
//!    question: the run stops past the pair and [`pay_resolve`] pays at once.
//! 2. Pay: with `rK` 0 the op does nothing. With 1 it zeroes `rK` and stops
//!    the run again (`max` 1); [`pay_resolve`] suspends past the op, opens
//!    an undo mark (D6) and writes 1 into `rK` **inside** it, then pushes
//!    an `Activate` frame with `flag::COST_ONLY` at stage `TOTAL` whose
//!    `ABILITY` field holds the entry's key. It runs the activation's own
//!    stages (total, the mana window, pay, cost parts: CR 601.2g, 601.2h),
//!    and, a mana-ability-shaped frame (`NO_STACK | MARKED`), closes its
//!    mark and pops with nothing more to do. Any failure on the way (the
//!    window's `DONE ABANDON`, a part that cannot be paid) rolls the mark
//!    back, which pops the frame and restores `rK` to 0: the `If` takes
//!    its "otherwise" branch. No stack object, no priority, no pass reset.
//!
//! A hybrid or Phyrexian symbol of the cost (a `FLEX_PIP` leg, CR 118.13b) is
//! chosen just before the payment: the frame starts at `ANNOUNCE`, not `TOTAL`,
//! and the readiness test asks whether some choice of the symbols pays.
//!
//! Cost: none for a routine without the op. One affordability test per ask,
//! one `Choose` frame; a yes adds one `Activate` frame and one mark. A
//! must payment has no `Choose` frame, so it costs one decision less.

use core::mem::offset_of;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FrameResolve};
use gx_state::store::d05_cast_resolve::CastFrame;

use super::Regs;
use crate::control::activate::{self, flag, stage};
use crate::control::choose::{self, kind};
use crate::control::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, admit, exec_error};
use crate::mana;

use gx_prog::op::{Arg, Ctx as Slot, Instr};
use gx_prog::spell::Ability;
use gx_state::event::EmitStore;
use gx_state::event::emit::open_mark_logged;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};

/// The ask op's or bit: set on the first option of a mandatory `OneOf`
/// payment (CR 118.8, 118.12), which asks only when the second option is also
/// payable and otherwise pays without asking.
pub const PAY_OR: u16 = 4;
/// The `index` operand's phase bit: set on the paying op.
const PAY_PHASE: u16 = 16;
/// The ask op's must bit: set on a payment that is not optional, which pays
/// without asking (CR 118.12). Beside [`PAY_UNLESS`] it asks, as nobody has to
/// activate a mana ability, but is not declined while the pool alone pays it
/// (CR 118.3c; [`owed`]).
pub const PAY_MUST: u16 = 32;
/// The ask op's unless bit: the payment's routine takes its consequence when
/// the cost was not paid ("unless you pay", CR 118.12); the `Choose` frame
/// then carries [`choose::UNLESS`].
pub const PAY_UNLESS: u16 = 64;
/// Both ops' payer bit: the payer is the seat in the register the `index`
/// operand's high byte numbers (`gx-compile` `routine::pay::PAY_PAYER`,
/// CR 118.12), not the resolving ability's controller. Beside [`PAY_SCALE`]
/// that register numbers the scale's amount and the payer's seat is in the
/// next one.
pub const PAY_PAYER: u16 = 128;
/// The ward bit of the `index` operand (CR 702.21a), set only by the built-in
/// Ward routine (`trigger::keyword`): the payer is the controller of the
/// stack object `ctx.source`. An explicit flag, never the `filter` operand:
/// that operand is a compiled payment's cost-entry offset, and an entry at
/// offset 1 is an ordinary payment. Ward has no [`PAY_PAYER`], so the bit
/// shares the payer register's byte.
pub const PAY_WARD: u16 = 1 << 14;
/// Both ops' scale bit (`gx-compile` `routine::pay::PAY_SCALE`, CR
/// 702.24a): the cost is paid once for each unit of the count in the
/// register the `index` operand's high byte numbers. It rides the `Choose`'s
/// `min` as [`SCALED`] with the register number in bits 1 to 3.
pub const PAY_SCALE: u16 = 1 << 13;
/// The ask op's any-amount bit (`gx-compile` `routine::pay_any::PAY_ANY`,
/// CR 107.1b): with [`PAY_SCALE`], the payer picks how many times the cost is
/// paid, 0 up to the most they can pay now, into the scale's register.
pub const PAY_ANY: u16 = 1 << 12;
/// The ask op's "one or more" bit beside [`PAY_ANY`] (`gx-compile`
/// `routine::pay_any::PAY_SOME`, CR 107.14, 118.12): the pick starts at 1, and
/// declining is its own answer (`DONE`).
pub const PAY_SOME: u16 = 1 << 11;
/// Where the ask op holds the most units the payer may pick beside [`PAY_ANY`], three bits; 0 is no bound
/// (`gx-compile` `routine::pay_any::MOST_SHIFT`, CR 603.12a). In the `Choose`'s `max` it is above the form.
pub const MOST_SHIFT: u16 = 1;
/// The `max` of the ask's `Choose` for a must payment that does not ask.
const MUST: u8 = 2;
/// The `max` of the ask's `Choose` for an any-amount payment.
const ANY: u8 = 4;
/// The `max` of the ask's `Choose` for a payment of one or more ([`PAY_SOME`]).
const SOME: u8 = 5;
/// The `Choose` `min` bit of a scaled payment.
const SCALED: u8 = 0x80;
/// The `Choose` `min` bit of a must payment that asks.
const OWED: u8 = 0x20;
/// The cost-only frame's scale: the cost plan's `x` field, holding [`SCALE_ON`]
/// with the count, or, for a payment of `{X}` (never scaled, `gx-compile`
/// `routine::pay`), the announced X itself.
pub(crate) const SCALE_AT: usize = offset_of!(CastFrame, plan) + 14;
/// The flag of a written scale: 0 in [`SCALE_AT`] is "not scaled".
pub(crate) const SCALE_ON: u16 = 0x8000;
/// The key bit of the payment's number.
const J: u16 = 1 << 15;

/// How many times a payment asked for `n` times is made.
#[inline]
fn times_paid(n: u32) -> u32 {
    // Engine point (CR 702.24a): wrong, a cost for each of `n` is paid once.
    if gx_state::mutant::on("pay-scale-ignored") {
        1
    } else {
        n
    }
}

/// `ab` with its mana cost paid `n` times (CR 702.24a); `None` when a pip
/// passes what a cost can hold, a payment no one can make. No time at all, a cost of energy alone takes
/// none, so a player with none can pay it (CR 118.5, 107.14).
pub(crate) fn scaled<'p>(ab: Ability<'p>, n: u32) -> Option<Ability<'p>> {
    let n = times_paid(n);
    let mut cost = ab.cost;
    for p in &mut cost {
        *p = u8::try_from(u32::from(*p).checked_mul(n)?).ok()?;
    }
    let energy = |l: &gx_prog::spell::Leg| l.part().does == gx_prog::part::Does::Energy;
    // Engine point (CR 118.5): wrong, a payment of no energy is not offered to a player with none.
    let none =
        n == 0 && ab.costs.iter().all(energy) && !gx_state::mutant::on("no-energy-asks-for-some");
    let costs = if none { &[] } else { ab.costs };
    Some(Ability { cost, costs, ..ab })
}

/// Whether `l` collects evidence of the X its payer picks (CR 701.59a): no number is printed.
fn evidence_x(l: &gx_prog::spell::Leg) -> bool {
    l.n == 0 && l.part().takes == gx_prog::part::Takes::Sum && l.part().gives()
}

/// Scales the cost legs of a `PAY_SCALE` payment by `n` into `buf` (CR 702.24a, 118.3, 118.5):
/// fixed life, sacrifice, and discard legs multiply their count by `n`, dropping legs whose scaled
/// count is 0. Returns `None` on overflow or more than 15 legs.
pub(crate) fn scale_legs(
    costs: &[gx_prog::spell::Leg],
    n: u32,
    buf: &mut [gx_prog::spell::Leg; 15],
) -> Option<usize> {
    use gx_prog::spell::leg;
    if costs.len() > buf.len() {
        return None;
    }
    let n = times_paid(n);
    let mut len = 0;
    for &l in costs {
        let mut l = l;
        if matches!(l.kind, leg::SACRIFICE | leg::DISCARD | leg::LIFE) {
            // Engine point (CR 702.24a, 118.3): wrong, a scaled non-mana cost leg takes at most one.
            let mult = if gx_state::mutant::on("scaled-cost-leg-takes-one") {
                n.min(1)
            } else {
                n
            };
            let total = u32::from(l.n).checked_mul(mult)?;
            if total == 0 {
                continue;
            }
            l.n = u16::try_from(total).ok()?;
        } else if evidence_x(&l) {
            // CR 107.3f: the pick is the X plus one.
            // Engine point (CR 701.59a): wrong, evidence is collected for one more than the X picked.
            let more = gx_state::mutant::on("evidence-x-asks-one-more");
            l.n = u16::try_from(n.saturating_sub(u32::from(!more))).ok()?;
        }
        if let Some(slot) = buf.get_mut(len) {
            *slot = l;
            len += 1;
        }
    }
    Some(len)
}

/// The key of payment `j` of the routine `routine`: what
/// `Program::cost_ability` is asked for.
pub const fn entry_key(routine: u16, j: u16) -> u16 {
    routine | if j & 1 == 0 { 0 } else { J }
}

impl Exec<'_> {
    /// Runs `PAY_COST rK, #index, #entry` (the module docs).
    pub(super) fn pay_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = (d, routine);
        let op = ins.op;
        let [a, b, _] = ins.args;
        let Arg::Reg(reg) = a else {
            return Err(ExecError::Operand { pc, op });
        };
        let ix = Self::imm(b);
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let paying = ix & PAY_PHASE != 0;
        let any = !paying && ix & PAY_ANY != 0;
        let must = ask_form(ix) == MUST;
        if paying && self.regs.r.get(usize::from(reg)).copied().unwrap_or(0) == 0 {
            return Ok(());
        }
        // `PAY_PAYER`: the payer is the seat in register `ix >> 8` (CR
        // 118.12: "unless its controller pays"). A value that names no seat
        // (no player to ask) is not paid. `PAY_WARD`: payer is the
        // controller of `ctx.event_a`, the targeting spell or ability (Ward,
        // CR 702.21a), its last known one once it left the stack; with no
        // record of it, skip. Otherwise the payer is the
        // resolving ability's controller.
        let ctl = if let Some(at) = payer_reg(ix) {
            let v = self.regs.r.get(at).copied().unwrap_or(u32::MAX);
            if (v as usize) >= super::seats(g) {
                self.set(a, 0);
                return Ok(());
            }
            v
        } else if ix & PAY_WARD != 0 {
            let tgt = self
                .ctx
                .slots
                .get(Slot::EventA as usize)
                .copied()
                .unwrap_or(0);
            // A spell the first of two wards countered is gone, but the
            // payment is still the controller's choice (CR 118.12a, 702.21a):
            // its last known controller is asked (CR 608.2h).
            let on_stack = super::live(g, tgt).and_then(|si| {
                let r = g.regions();
                r.slots
                    .get(si)
                    .filter(|s| s.zone == gx_state::zone::stack(r.n))
                    .map(|s| u32::from(s.controller()))
            });
            let Some(c) = on_stack.or_else(|| {
                (tgt != 0 && !gx_state::mutant::on("ward-gone-no-ask"))
                    .then(|| crate::act::held_lki(g, self.group, tgt))
                    .flatten()
                    .map(|e| u32::from(e.controller()))
            }) else {
                self.set(a, 0);
                return Ok(());
            };
            c
        } else {
            self.ctx
                .slots
                .get(Slot::Controller as usize)
                .copied()
                .unwrap_or(0)
        };
        let seat = Self::seat(g, ctl, pc, op)?;
        let scale = if ix & PAY_SCALE != 0 {
            SCALED | ((ix >> 8) as u8 & 7) << 1
        } else {
            0
        };
        // No answer yet is "not paid": a seat that leaves first declines.
        self.set(a, 0);
        if any {
            self.set(Arg::Reg((ix >> 8 & 7) as u8), 0);
        }
        // A must payment pays at the ask and resumes past its paired pay op
        // (`pay_resolve`'s `max` 2); every other op resumes at the next one.
        let next = if must {
            pc.wrapping_add(2)
        } else {
            pc.wrapping_add(1)
        };
        Err(ExecError::Choose {
            pc: next,
            kind: kind::PAY,
            seat,
            min: (ix & 1) as u8
                | scale
                | if ix & PAY_UNLESS != 0 {
                    choose::UNLESS | if ix & PAY_MUST != 0 { OWED } else { 0 }
                } else {
                    0
                },
            max: ask_form(ix),
            reg,
        })
    }
}

/// The `max` of the `Choose` an `index` operand `ix` poses: which payment it is.
fn ask_form(ix: u16) -> u8 {
    let paying = ix & PAY_PHASE != 0;
    if !paying && ix & PAY_ANY != 0 {
        (if ix & PAY_SOME != 0 { SOME } else { ANY }) | ((ix >> MOST_SHIFT & 7) as u8) << 4
    } else if ix & (PAY_MUST | PAY_UNLESS) == PAY_MUST {
        MUST
    } else if ix & PAY_OR != 0 {
        3
    } else {
        u8::from(paying)
    }
}

/// The register holding the payer's seat for an `index` operand `ix` that
/// names another payer (CR 118.12), `None` for the controller or a ward.
/// Beside [`PAY_SCALE`] the high byte numbers the scale's register and the
/// seat is in the register after it.
fn payer_reg(ix: u16) -> Option<usize> {
    // Engine point (CR 118.12): wrong, a scaled payment by another player is
    // asked of the resolving ability's controller.
    if ix & PAY_PAYER == 0
        || (ix & PAY_SCALE != 0 && gx_state::mutant::on("scaled-payer-is-controller"))
    {
        return None;
    }
    Some(if ix & PAY_SCALE != 0 {
        usize::from(ix >> 8 & 7) + 1
    } else {
        usize::from(ix >> 8)
    })
}

/// The resolving ability's key base and the object whose cost entry it is:
/// the routine id the stack object resolves with, and its source (a spell's
/// own object for a spell).
fn stack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(u16, ObjRef)> {
    let o = ObjRef::from_u32(cx.read(f.at as usize + offset_of!(FrameResolve, obj), 4) as u32);
    let r = cx.g.regions();
    let si = gx_state::store::resolve(r.slots, o)?;
    let s = r.slots.get(si as usize)?;
    let src = if s.stack_source != 0 {
        ObjRef::from_u32(s.stack_source)
    } else {
        o
    };
    Some((s.stack_ability, src))
}

/// The X the resolving object announced, as `ctx.x` reads it (CR 107.3a,
/// 608.2b; `control::resolve`): a spell's or an activated ability's `cast_x`,
/// 0 for a triggered ability (its `cast_x` holds a subject's row, never an X).
fn resolving_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u32 {
    use gx_state::event::push_ability::ACTIVATED;
    let o = ObjRef::from_u32(cx.read(f.at as usize + offset_of!(FrameResolve, obj), 4) as u32);
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let Some(s) = gx_state::store::resolve(r.slots, o).and_then(|si| r.slots.get(si as usize))
    else {
        return 0;
    };
    if s.stack_source != 0 && s.cast_flags & ACTIVATED == 0 {
        return 0;
    }
    if gx_state::mutant::on("pay-x-ignored") {
        return 0;
    }
    // CR 107.1b: a cost of a number below 0 is one of 0.
    u32::from(crate::control::cast::paid_cost::shown_x(Some(prog), s))
}

/// `ab` with its `{X}` symbols (`leg::X_MANA`, CR 107.3a, 118.12) paid as the
/// X `x`: `x` added once per symbol to the generic part; `None` when the
/// total passes what a cost can hold, a payment no one can make. An ability
/// with no such leg is `ab` as it is.
fn with_x<'p>(ab: Ability<'p>, x: u32) -> Option<Ability<'p>> {
    let Some(n) = ab
        .costs
        .iter()
        .find(|l| l.kind == gx_prog::spell::leg::X_MANA)
        .map(|l| u32::from(l.n))
    else {
        return Some(ab);
    };
    let mut cost = ab.cost;
    let g = cost.get_mut(gx_prog::spell::GENERIC)?;
    *g = u8::try_from(u32::from(*g).checked_add(n.checked_mul(x)?)?).ok()?;
    Some(Ability { cost, ..ab })
}

/// Whether `ab` pays an `{X}` (`leg::X_MANA`).
fn has_x(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| l.kind == gx_prog::spell::leg::X_MANA)
}

/// Payment `j` of the resolution in `f`: the source, the routine and the cost.
fn entry<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
    j: u8,
) -> Option<(ObjRef, u16, Ability<'p>)> {
    let prog = cx.env.derive.prog;
    let (r, src) = stack(cx, f).filter(|&(r, _)| r < J)?;
    let key = entry_key(r, u16::from(j));
    let ab =
        crate::trigger::keyword::ward_cost_ability(prog, key).or_else(|| prog.cost_ability(key))?;
    // CR 118.6: with no mana cost there is nothing that pays it.
    let ab = activate::cost_only::of_source(cx, src, ab)?;
    Some((src, r, ab))
}

/// The X that `ab` is paid with, if it has one, and what it comes to with that or paid `n` times.
/// CR 107.3a, 118.12: "pays {X}" is the X the resolving object announced; the cost-only frame
/// carries it ([`begin`]) and adds it at its total. A pick of the X (an any-amount ask with an
/// `{X}`, `routine::pay_any`) is one more than the X: 0 declined (CR 107.3f).
fn priced<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
    ab: Ability<'p>,
    n: Option<u32>,
) -> (Option<u32>, Option<Ability<'p>>) {
    let x = has_x(&ab).then(|| match n {
        Some(n) => n.saturating_sub(1),
        None => resolving_x(cx, f),
    });
    let paid = match x {
        Some(x) => with_x(ab, x),
        None => n.map_or(Some(ab), |n| scaled(ab, n)),
    };
    (x, paid)
}

/// Whether the pool of `seat` alone pays what the resolution in `f` tells it to pay, its ask's `min`
/// being `ask`: only the mana abilities are left to the player (CR 118.3c, 118.12). A rule that lets mana
/// be spent as another colour is about casting spells in every card that compiles, so none is asked here;
/// one over every payment (95c3976c, ae1f2ab5) has to be (CR 609.4b).
pub(crate) fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    ask: u8,
) -> bool {
    // Engine point (CR 118.12, wrong): the payer may keep the mana in the pool.
    if ask & OWED == 0 || gx_state::mutant::on("must-payment-keeps-the-pool") {
        return false;
    }
    let n = (ask & SCALED != 0).then(|| {
        let reg = 4 * usize::from(ask >> 1 & 7);
        cx.read(f.at as usize + offset_of!(FrameResolve, regs) + reg, 4) as u32
    });
    let of = entry(cx, f, ask & 1).and_then(|(_, _, ab)| priced(cx, f, ab, n).1);
    let pool = mana::pool(cx.g, seat);
    of.is_some_and(|ab| {
        // What a resolution tells a player to pay is of no object.
        let admit = admit::cost_only(cx, (u16::MAX, ab.effect.routine), &ab.cost);
        mana::plan(&pool, &ab.cost, admit).is_some()
    })
}

/// Whether `seat` can pay the resolving cost `ab` with optional scale `scale` (CR 702.24a, 118.3).
fn ready_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    me: u16,
    ab: &Ability<'_>,
    scale: Option<u32>,
) -> Result<bool, StepError> {
    let Some(n) = scale else {
        return activate::cost_only::ready_any(cx, seat, me, ab);
    };
    let mut leg_buf = [gx_prog::spell::Leg {
        kind: 0,
        n: 0,
        filter: gx_prog::filter::Filter::ANY,
    }; 15];
    let Some(len) = scale_legs(ab.costs, n, &mut leg_buf) else {
        return Ok(false);
    };
    let scaled = Ability {
        costs: leg_buf.get(..len).unwrap_or(&[]),
        ..*ab
    };
    activate::cost_only::ready_any(cx, seat, me, &scaled)
}

/// The pay family's choice in a resolution: the module docs' two phases.
pub(super) fn pay_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        seat,
        min: min_bits,
        max,
        reg,
        ..
    } = e
    else {
        return Err(exec_error(e, last));
    };
    let min = min_bits & 0x01;
    // CR 702.24a: the count the scaled cost is paid for, read once here.
    let n = (min_bits & SCALED != 0).then(|| {
        let at = usize::from(min_bits >> 1 & 7);
        regs.r.get(at).copied().unwrap_or(0)
    });
    let prog = cx.env.derive.prog;
    let live = (cx.live_mask() >> seat.min(7)) & 1 != 0;
    let Some((src, r, ab)) = entry(cx, f, min).filter(|_| live) else {
        crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
        return Ok(Flow::Continue);
    };
    if max & 15 == ANY || max & 15 == SOME {
        let at = (pc, seat, min_bits, max);
        return any_amount(cx, f, regs, kept, at, (src, ab));
    }
    let (x, paid) = priced(cx, f, ab, n);
    let Some(ab) = paid else {
        crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
        return Ok(Flow::Continue);
    };
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let gone = activate::cost_only::source_gone(cx, src, &ab);
    // CR 118.12, 119.4: "pay life equal to ...", the amount read as the payment
    // is made; more life, or energy, than the payer has is not offered.
    let short = !activate::cost_only::units_ready(cx, seat, &ab, n.unwrap_or(0));
    let me = activate::cost_only::place(cx, src);
    let ready = ready_for(cx, seat, me, &ab, n.filter(|_| x.is_none()))?;
    if gone || short || !ready {
        crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
        // Engine point (CR 400.7): a payment that moves a source that left
        // counts as made, though nothing moved.
        if gone && gx_state::mutant::on("pay-moves-gone-source") {
            cx.set(
                f.at as usize + offset_of!(FrameResolve, regs) + 4 * usize::from(reg),
                4,
                1,
            )?;
        }
        return Ok(Flow::Continue);
    }
    if max == 3 || max == 0 {
        let at = (pc, seat, reg, max);
        return ask(cx, f, (regs, kept), at, (src, r, min_bits, &ab));
    }
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    // An X payment writes the raw X into the same field (never beside a scale).
    let scale = match x {
        Some(x) => x as u16,
        None => n.map_or(0, |n| SCALE_ON | n.min(u32::from(!SCALE_ON)) as u16),
    };
    begin(
        cx,
        f,
        seat,
        src,
        (entry_key(r, u16::from(min)), flex_of(prog, r, min), false),
        reg,
        scale,
    )?;
    Ok(Flow::Continue)
}

/// The ask of a payment with one option or an any-of (`max` 0 or 3).
/// CR 118.8, 118.12: the first option of a mandatory `OneOf` asks only when
/// the second option (`j = 1`) is also payable; otherwise it pays at once and
/// skips its paired pay op. CR 608.2d, 701.4a: "you may behold" one object, or
/// reveal one card or exile one from any graveyard ([`lone_pick`]), is one pick
/// list, `DONE` declining (the mark rolls back, `rK` 0). A payment with an "if you
/// don't" (`unless`) is asked for with a yes or no, and then the pick.
fn ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (regs, kept): (&Regs, [u64; 2]),
    (pc, seat, reg, max): (u16, u8, u8, u8),
    (src, r, bits, ab): (ObjRef, u16, u8, &Ability<'_>),
) -> Result<Flow, StepError> {
    let (min, unless) = (bits & 0x01, bits & choose::UNLESS);
    let prog = cx.env.derive.prog;
    let behold =
        max == 0 && unless == 0 && lone_pick(ab) && !gx_state::mutant::on("behold-asked-first");
    let alt = match prog.cost_ability(entry_key(r, 1)).filter(|_| max == 3) {
        Some(alt) => {
            let me = activate::cost_only::place(cx, src);
            activate::cost_only::ready_any(cx, seat, me, &alt)?
        }
        None => false,
    };
    let now = behold || (max == 3 && !alt);
    let at = if now { pc.wrapping_add(1) } else { pc };
    crate::control::resolve::suspend(cx, f, regs, at, kept)?;
    let key = (entry_key(r, u16::from(min)), flex_of(prog, r, min), behold);
    if now {
        begin(cx, f, seat, src, key, reg, 0)?;
    } else {
        push_pay_ask(cx, f.at, (seat, reg), bits, has_mana(ab))?;
    }
    Ok(Flow::Continue)
}

/// Whether [`ask`] makes one pick list of `ab` when no "if you don't" follows: `ab` is exactly one object to show (CR 701.4a, 701.20a) or one card of any graveyard, with no
/// mana: what `gx-compile` `routine::pay_chosen` makes no pick list of.
fn lone_pick(ab: &Ability<'_>) -> bool {
    use gx_prog::part::{Does, Takes, flag, from};
    let [l] = ab.costs else {
        return false;
    };
    let p = l.part();
    let any_yard = p.draws(from::YARD) && p.has(flag::ANYONE);
    !has_mana(ab) && p.takes == Takes::Pick && l.n == 1 && (p.does == Does::Show || any_yard)
}

/// Whether the payment `r`'s option `j` has a symbol to announce.
fn flex_of(prog: &dyn gx_view::ce::part::Program, r: u16, j: u8) -> bool {
    prog.cost_ability(entry_key(r, u16::from(j)))
        .is_some_and(|ab| activate::cost_only::is_flex(&ab))
}

/// Whether the payment's cost has mana to pay (CR 605.3a).
fn has_mana(ab: &Ability<'_>) -> bool {
    ab.cost != [0; 8] || activate::cost_only::is_flex(ab)
}

/// Pushes a `kind::PAY` ask frame for `seat` above `Resolve` frame `dest`,
/// marking it as a mana payment ask when `has_mana` is true (CR 605.3a);
/// `bits` is the `min` of the routine's own ask.
fn push_pay_ask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    (seat, reg): (u8, u8),
    bits: u8,
    has_mana: bool,
) -> Result<(), StepError> {
    let spec = choose::Spec {
        kind: kind::PAY | bits & choose::UNLESS,
        seat,
        min: 0,
        max: 1,
        apnap: false,
        dest,
        reg,
    };
    let at = choose::push(cx, &spec)?;
    if has_mana {
        choose::pay::set_mana(cx, at, bits)?;
    }
    Ok(())
}

/// The ask of an any-amount payment (CR 107.1b): the most units of `ab` that
/// `seat` can pay now, then the pick of how many, delivered into the scale's
/// register (the module docs). With none payable the register stays 0.
fn any_amount<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    regs: &Regs,
    kept: [u64; 2],
    (pc, seat, min_bits, form): (u16, u8, u8, u8),
    (src, ab): (ObjRef, Ability<'_>),
) -> Result<Flow, StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let me = activate::cost_only::place(cx, src);
    // Payable amounts only shrink as the count grows: bisect the most.
    let (mut lo, mut hi) = (0, u32::from(gx_prog::op::ANY_MOST));
    // CR 107.14: an energy unit is paid out of the count held, which the mana
    // bisect below does not see.
    if let Some(m) = activate::cost_only::energy_most(cx, seat, &ab) {
        hi = hi.min(m);
    }
    // Engine point (CR 603.12a): wrong, a cost is paid more often than the text lets it be.
    if form >> 4 != 0 && !gx_state::mutant::on("pay-times-unbounded") {
        hi = hi.min(u32::from(form >> 4));
    }
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        // CR 107.3f: an `{X}` is picked as the cost is paid; the pick is the
        // X plus one, so the first unit pays the rest of the cost with X 0.
        let units = if has_x(&ab) {
            with_x(ab, mid - 1)
        } else {
            scaled(ab, mid)
        };
        let ok = match units {
            Some(s) => ready_for(cx, seat, me, &s, (!has_x(&ab)).then_some(mid))?,
            None => false,
        };
        if ok {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let lo = if gx_state::mutant::on("pay-any-offers-none") {
        0
    } else {
        lo
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    if lo == 0 {
        return Ok(Flow::Continue);
    }
    let spec = choose::Spec {
        kind: kind::OPTION,
        seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg: min_bits >> 1 & 7,
    };
    let at = choose::push(cx, &spec)?;
    if has_x(&ab) || ab.costs.iter().any(evidence_x) {
        choose::option::set_pay_x(cx, at, lo as u8 + 1)?;
    } else if form & 15 == SOME {
        choose::option::set_some(cx, at, lo as u8 + 1)?;
    } else {
        choose::option::set_count(cx, at, lo as u8 + 1)?;
    }
    Ok(Flow::Continue)
}

/// Opens the payment's undo mark, writes 1 into `rK` inside it and pushes
/// the cost-only `Activate` frame at stage `TOTAL` (the module docs).
fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
    (key, flex, decline): (u16, bool, bool),
    reg: u8,
    scale: u16,
) -> Result<(), StepError> {
    const H: usize = FrameHeader::SIZE;
    let mut body = [0u8; CastFrame::SIZE - H];
    let mut put = |at: usize, v: &[u8]| {
        if let Some(b) = body.get_mut(at - H..at - H + v.len()) {
            b.copy_from_slice(v);
        }
    };
    put(offset_of!(CastFrame, obj), &src.to_u32().to_le_bytes());
    put(offset_of!(CastFrame, ability), &key.to_le_bytes());
    put(offset_of!(CastFrame, seat), &[seat]);
    put(SCALE_AT, &scale.to_le_bytes());
    put(
        offset_of!(CastFrame, flags),
        &[flag::NO_STACK
            | flag::MARKED
            | flag::COST_ONLY
            | if decline { flag::DECLINE } else { 0 }],
    );
    let h = open_mark_logged::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    put(offset_of!(CastFrame, mark), &h.0.to_le_bytes());
    // CR 118.13b: a hybrid or Phyrexian symbol of the cost is chosen just
    // before it is paid, at the announce stage.
    let first = if flex && !gx_state::mutant::on("pay-hybrid-unasked") {
        stage::ANNOUNCE
    } else {
        stage::TOTAL
    };
    let at = f.at as usize + offset_of!(FrameResolve, regs) + 4 * usize::from(reg);
    // Inside the mark: a rollback puts 0 back (the "otherwise" branch).
    cx.set(at, 4, 1)?;
    if let Err(e) = cx.push(FrameKind::Activate, first, &body) {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    Ok(())
}

/// The pay family's choice in a mana ability's activation: today's refusal.
pub(super) fn pay_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}
