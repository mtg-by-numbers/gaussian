//! `gx-core::control::activate::flex`: the hybrid and Phyrexian symbols of an
//! activated ability's mana cost (CR 107.4e, 107.4f, 602.2b, 601.2b, 601.2f,
//! 118.13), carried as [`leg::FLEX_PIP`] legs in printed order.
//!
//! The activator announces how each symbol is paid at stage
//! [`super::stage::ANNOUNCE`], after the ability is put on the stack and
//! before its targets (CR 602.2b applies 601.2b to 601.2c): one `Choose`
//! decision per symbol, its options the symbol's (`CHOOSE | option`). The
//! choices sit in the frame's cost plan as a `Cast` frame's do
//! (`cast::flex`): two bits each at `legs[0..2]`, the cursor at `legs[2]`.
//! Stage `TOTAL` adds each mana option to the locked total (CR 601.2f); a
//! life option is paid in the cost stage as a leg of 2 life (CR 119.4,
//! 601.2h, [`life_at`]).
//!
//! A listing offers the ability when some assignment of the symbols, with
//! enough life for its life options, pays (CR 602.2b, 118.3; [`pays`]); it
//! offers an option only while some assignment of the symbols after it,
//! with the announced ones and the ability's own cost, still pays
//! (CR 602.2b, 601.2h, 727.2: a choice that makes the cost unpayable is
//! never one the player may make). The payment search says it ([`offered`]),
//! and the count of the mana where the search has no answer. The `Cast` frame's
//! announcement shares the rule but not this code
//! ([`crate::control::cast::flex`]).
//!
//! A [`spell_legs::MANA_COST_OF_SOURCE`] leg stands for its source's own
//! symbols, in the side-list's order, at its place among the legs
//! ([`super::source_cost::flex`], CR 107.4e, 602.2b): they are announced, added
//! and paid with life as the ability's own, the life at that leg.
//!
//! Cost: an ability with no such leg never enters this module past one scan
//! of its legs.

use gx_prog::spell::{Ability, FlexPip, Leg, Pips, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{PLAN, afford::Afford, xcost};
use crate::control::question::choice;
use crate::control::question::packed::{Of, Price};
use crate::legal::{Sink, arg_of, class, class_of, code};

/// Packed 2-bit choices for up to [`MAX_FLEX`] symbols (`CostPlan.legs[0..2]`).
const CHOICES_AT: usize = PLAN + 22;
/// Cursor of symbols already announced (`CostPlan.legs[2]`).
const IDX_AT: usize = PLAN + 24;
/// The most symbols the choices hold (8 x 2 bits); the compiler refuses more.
const MAX_FLEX: usize = 8;

/// The symbols of leg `l`: its own, or `src`, its source's, for the source's
/// mana cost; none for any other leg.
fn leg_pips<'a>(l: &Leg, src: &'a [FlexPip]) -> impl Iterator<Item = FlexPip> + 'a {
    let (one, many) = match l.kind {
        leg::FLEX_PIP => (Some(FlexPip::unpack(l.n)), &[][..]),
        spell_legs::MANA_COST_OF_SOURCE => (None, src),
        _ => (None, &[][..]),
    };
    one.into_iter().chain(many.iter().copied())
}

/// The ability's symbols, in printed order; `src` its source's
/// ([`super::source_cost::flex`]).
fn pips<'a>(ab: &'a Ability<'_>, src: &'a [FlexPip]) -> impl Iterator<Item = FlexPip> + 'a {
    ab.costs
        .iter()
        .flat_map(move |l| leg_pips(l, src))
        .take(MAX_FLEX)
}

/// The symbols of `ab`'s own legs, in printed order.
pub(super) fn symbol_legs(ab: &Ability<'_>) -> impl Iterator<Item = FlexPip> {
    let own = ab.costs.iter().filter(|l| l.kind == leg::FLEX_PIP);
    own.map(|l| FlexPip::unpack(l.n))
}

/// Whether `ab` may have a symbol to announce: a symbol leg, or its source's
/// mana cost, whose symbols the frame reads.
pub(in crate::control) fn any(ab: &Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| l.kind == leg::FLEX_PIP || l.kind == spell_legs::MANA_COST_OF_SOURCE)
}

fn life<G: gx_state::event::EmitStore>(g: &mut G, seat: u8) -> i32 {
    g.regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, |s| s.life)
}

/// The symbols of `ab` in printed order, in a fixed buffer and counted (at
/// most [`MAX_FLEX`]; the compiler refuses a cost with more).
fn symbols(ab: &Ability<'_>, src: &[FlexPip]) -> ([FlexPip; MAX_FLEX], usize) {
    let mut buf = [FlexPip::hybrid(0, 0); MAX_FLEX];
    let mut n = 0;
    for (d, p) in buf.iter_mut().zip(pips(ab, src)) {
        *d = p;
        n += 1;
    }
    (buf, n)
}

/// [`symbols`] of the ability's own legs.
pub(in crate::control) fn own_symbols(ab: &Ability<'_>) -> ([FlexPip; MAX_FLEX], usize) {
    symbols(ab, &[])
}

/// The life `ab`'s own life legs cost, the identity leg included (CR 119.4,
/// 903.4); an identity leg with no amount is unpayable and counted as 0 here
/// (`costs::payable` refuses the ability).
fn life_legs<G: GameStore>(g: &mut G, seat: u8, ab: &Ability<'_>) -> i32 {
    ab.costs
        .iter()
        .map(|l| match l.kind {
            leg::LIFE => i32::from(l.n),
            leg::LIFE_IDENTITY | spell_legs::LIFE_HALF => {
                super::costs::identity_amount(g, seat, l.kind)
                    .map_or(0, |n| i32::try_from(n).unwrap_or(i32::MAX))
            }
            _ => 0,
        })
        .sum()
}

/// The life left to the symbols' life options: the seat's life less the
/// ability's own life legs, and nothing a life option may spend while "can't
/// lose life" holds (CR 119.4, 119.8).
fn spare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ab: &Ability<'_>,
) -> i32 {
    let s = life(cx.g, seat) - life_legs(cx.g, seat, ab);
    super::super::pay::spare_life(cx, seat, s)
}

/// `ab`'s cost and the life left to it, with the announced X added
/// (CR 107.3a, 601.2f) and the symbols before `upto` announced as `choices`
/// (CR 601.2b).
fn prefix<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
    choices: u16,
    upto: usize,
) -> (Pips, i32) {
    let x = xcost::announced(cx, f);
    let mut cost = if x > 0 && xcost::count(ab) > 0 {
        xcost::with_x(ab, x)
    } else {
        ab.cost
    };
    let mut spare = spare(cx, seat, ab);
    let src = super::source_cost::flex_in_frame(cx, f, ab);
    for (i, p) in pips(ab, src).take(upto).enumerate() {
        let mut paid = 0u16;
        p.apply(opt(choices, i), &mut cost, &mut paid);
        spare -= i32::from(paid);
    }
    (cost, spare)
}

fn state<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (u16, usize) {
    let at = f.at as usize;
    (
        cx.read(at + CHOICES_AT, 2) as u16,
        cx.read(at + IDX_AT, 1) as usize,
    )
}

const fn opt(choices: u16, i: usize) -> u8 {
    ((choices >> (2 * i)) & 3) as u8
}

/// The symbol still to announce, if any.
pub(super) fn pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Option<FlexPip> {
    let (_, idx) = state(cx, f);
    let src = super::source_cost::flex_in_frame(cx, f, ab);
    pips(ab, src).nth(idx)
}

/// The pending symbol's options that leave a full payment possible
/// (CR 118.13, 602.2b, 601.2h): a life option only while the activator has
/// 2 more life than the options before it pay (CR 119.4), any option only
/// while some assignment of the symbols after it pays (CR 727.2). Since the
/// ability was listed by [`pays`], an option it announced before has a
/// completion too, so the list is never empty.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let Some(pip) = pending(cx, f, ab) else {
        return Ok(());
    };
    let (mut af, mut out, mut counts) = (Afford::new(), 0u8, 0u8);
    for o in 0..pip.options() {
        match offered(cx, (f, seat), ab, o)? {
            Some(ok) => out |= u8::from(ok) << o,
            None => counts |= 1 << o,
        }
    }
    if out == 0 {
        // A list of plays that went by the count is not taken back.
        counts = u8::MAX;
    }
    for o in 0..pip.options() {
        let ok = match counts >> o & 1 {
            0 => out >> o & 1 != 0,
            _ => offers(cx, f, seat, ab, &mut af, o)?,
        };
        if !ok {
            continue;
        }
        if !sink.push(code(class::CHOOSE, u32::from(o))) {
            return Ok(());
        }
    }
    Ok(())
}

/// What the payment search says of option `o` for the pending symbol, the symbols after it paid some way
/// (CR 602.2b, 601.2g, 601.2h, 107.4e, 107.4f); `None` where it has no answer. The list of plays asked it
/// too, and it knows ways to pay that the count does not, as one source that is used twice.
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    ab: &Ability<'_>,
    o: u8,
) -> Result<Option<bool>, StepError> {
    let src = super::source_cost::flex_in_frame(cx, f, ab);
    let (buf, _) = symbols(ab, src);
    let (choices, idx) = state(cx, f);
    let Some(&pip) = buf.get(idx) else {
        return Ok(Some(false));
    };
    let (mut paid, mut before) = (0u16, 0u16);
    // The total as it is locked later (`stages::total`).
    let slot = ObjRef::from_u32(cx.read(f.at as usize + super::OBJ, 4) as u32).slot;
    let mut base = super::costs::reduce::total(cx, seat, slot, ab)?;
    for (i, p) in pips(ab, src).take(idx).enumerate() {
        // The life for these is in the question already ([`life_at`]).
        p.apply(opt(choices, i), &mut base, &mut before);
    }
    pip.apply(o, &mut base, &mut paid);
    if i32::from(paid) > prefix(cx, f, seat, ab, choices, idx).1 {
        return Ok(Some(false));
    }
    if xcost::count(ab) > 0 {
        xcost::total(cx, f, ab, &mut base);
    }
    Ok(searched(cx, (f, seat), ab, (base, paid), idx + 1))
}

/// Whether the payment search finds a way to pay for the ability of frame `f` at the total `base` and `paid`
/// life with its symbols from `next` on paid some way; `None` where it has no answer.
pub(super) fn searched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    ab: &Ability<'_>,
    (base, paid): (Pips, u16),
    next: usize,
) -> Option<bool> {
    let (buf, n) = symbols(ab, super::source_cost::flex_in_frame(cx, f, ab));
    let rest = buf.get(next..n).unwrap_or(&[]);
    let ab = &xcost::kept_at(ab, xcost::announced(cx, f));
    choice::some_way(rest, &mut |more, life| {
        let mut total = base;
        for (t, m) in total.iter_mut().zip(more) {
            *t = t.checked_add(*m)?;
        }
        super::costs::reduce::refloor(ab, &mut total);
        let life = paid.checked_add(life)?;
        choice::pays(cx, seat, Of::Window(f), Price { total, life })
    })
}

/// Whether the count of the mana says that announcing option `o` for the
/// pending symbol leaves a full payment possible (CR 602.2b, 601.2h): the
/// life for it, then some assignment of the symbols after it, pays the whole
/// cost.
fn offers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
    af: &mut Afford,
    o: u8,
) -> Result<bool, StepError> {
    let src = super::source_cost::flex_in_frame(cx, f, ab);
    let (buf, n) = symbols(ab, src);
    let (choices, idx) = state(cx, f);
    let Some(&pip) = buf.get(idx) else {
        return Ok(false);
    };
    let (mut cost, spare) = prefix(cx, f, seat, ab, choices, idx);
    let ab = &xcost::kept_at(ab, xcost::announced(cx, f));
    let mut paid = 0u16;
    pip.apply(o, &mut cost, &mut paid);
    let left = spare - i32::from(paid);
    if left < 0 {
        return Ok(false);
    }
    let slot = ObjRef::from_u32(cx.read(f.at as usize + super::OBJ, 4) as u32).slot;
    let made = cx.read(f.at as usize + super::FLAGS, 1) as u8 & super::flag::COST_ONLY != 0;
    search(
        cx,
        (seat, slot, (ab, made), af),
        cost,
        buf.get(idx + 1..n).unwrap_or(&[]),
        left,
    )
}

/// Records the pending symbol's option.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    ab: &Ability<'_>,
    action: u32,
) -> Result<(), StepError> {
    let pip = pending(cx, f, ab).ok_or(StepError::OutOfRange)?;
    let o = u8::try_from(arg_of(action)).map_err(|_| StepError::OutOfRange)?;
    if class_of(action) != class::CHOOSE || o >= pip.options() {
        return Err(StepError::OutOfRange);
    }
    // Engine point (CR 118.13): wrong, a two-way symbol records the option
    // not taken.
    let o = if gx_state::mutant::on("pip-choice-flipped") && pip.options() == 2 {
        1 - o
    } else {
        o
    };
    let (choices, idx) = state(cx, f);
    if pip.is_life(o) && prefix(cx, f, seat, ab, choices, idx).1 < 2 {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let next = (choices & !(3 << (2 * idx))) | u16::from(o) << (2 * idx);
    cx.set(at + CHOICES_AT, 2, u64::from(next))?;
    cx.set(at + IDX_AT, 1, (idx + 1) as u64)
}

/// The announced mana options added to `cost` (CR 601.2f).
pub(super) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    cost: &mut Pips,
) {
    let (choices, _) = state(cx, f);
    let mut paid = 0u16;
    let src = super::source_cost::flex_in_frame(cx, f, ab);
    for (i, p) in pips(ab, src).enumerate() {
        p.apply(opt(choices, i), cost, &mut paid);
    }
}

/// The life leg `i` of `ab` pays: 2 for each of its symbols announced as
/// life (CR 107.4f, 119.4), else 0.
pub(super) fn life_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
    i: usize,
) -> u16 {
    let src = super::source_cost::flex_in_frame(cx, f, ab);
    let k: usize = (ab.costs.iter().take(i))
        .map(|l| leg_pips(l, src).count())
        .sum();
    let Some(l) = ab.costs.get(i) else {
        return 0;
    };
    let (choices, _) = state(cx, f);
    let each = 2 - u16::from(gx_state::mutant::on("phyrexian-life-costs-one"));
    (leg_pips(l, src).enumerate())
        .filter(|&(j, p)| k + j < MAX_FLEX && p.is_life(opt(choices, k + j)))
        .map(|_| each)
        .sum()
}

/// Whether some assignment of `ab`'s symbols pays (CR 602.2b, 118.3): its
/// mana options with the fixed cost through [`super::afford::pays`], its
/// life options against the activator's life less the ability's life legs
/// (CR 119.4). At most 3^8 assignments; a real card has at most four
/// symbols of two options. `made`: the cost is of no ability (a special action's, a payment an instruction
/// makes), so the mana that pays it is judged as [`super::cost_only::ready`] does (CR 106.6, 116.2, 118.12).
pub(super) fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (ab, made): (&Ability<'_>, bool),
    af: &mut Afford,
) -> Result<bool, StepError> {
    let src = super::source_cost::flex(cx, slot, ab);
    let (buf, n) = symbols(ab, src);
    let spare = spare(cx, seat, ab);
    search(
        cx,
        (seat, slot, (ab, made), af),
        ab.cost,
        buf.get(..n).unwrap_or(&[]),
        spare,
    )
}

type Who<'a, 'b, 'c> = (u8, u16, (&'a Ability<'b>, bool), &'c mut Afford);

fn search<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    w: Who<'_, '_, '_>,
    base: Pips,
    rest: &[FlexPip],
    spare: i32,
) -> Result<bool, StepError> {
    let (seat, slot, (ab, made), af) = w;
    let Some((&pip, tail)) = rest.split_first() else {
        let mut one = Ability { cost: base, ..*ab };
        super::costs::reduce::refloor(ab, &mut one.cost);
        let base = one.cost;
        // Engine point (CR 106.6, 116.2b, wrong): with a hybrid symbol the cost is an ability's.
        if !made || base == [0; 8] || gx_state::mutant::on("hybrid-cost-is-an-abilitys") {
            return super::afford::pays(cx, seat, slot, &one, af);
        }
        let admit = crate::control::admit::cost_only(cx, (slot, ab.effect.routine), &base);
        return super::afford::pays_with_admit(cx, seat, slot, &one, af, admit);
    };
    for o in 0..pip.options() {
        let mut next = base;
        let mut paid = 0u16;
        pip.apply(o, &mut next, &mut paid);
        let left = spare - i32::from(paid);
        if left < 0 {
            continue;
        }
        if search(cx, (seat, slot, (ab, made), &mut *af), next, tail, left)? {
            return Ok(true);
        }
    }
    Ok(false)
}
