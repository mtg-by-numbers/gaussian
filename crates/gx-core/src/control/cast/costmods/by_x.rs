//! `gx-core::control::cast::costmods::by_x`: the price of a spell with `{X}` that differs with X by
//! more than X itself: X says which targets are legal, and a target can make the spell cost less
//! (CR 601.2c, 601.2f).
//!
//! A higher X can then cost less than a lower one, and a price asked at one X says nothing of the
//! next. From some X on the same targets are legal and the total rises with X again. Each X below
//! it is priced by itself ([`most`]), and the ones between that cannot be paid are not offered
//! ([`XTop::has`]).
//!
//! Cost: one compare for a spell without `{X}`, and [`eased::ahead`] for one with it.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md) "X max".

use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::candidates::feasible::x;
use super::super::controller;
use super::{at_total_with, eased};
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// The most X priced one by one: no mana value a card compares with is as high.
const EACH: usize = 64;

/// The (increase, reduction, coloured-only reduction) pips of the modifiers.
pub(in crate::control::cast) type Mods = (Pips, Pips, Pips);

/// The X a caster can pay: up to `most`, less the `short` ones, a bit for each X under [`EACH`].
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct XTop {
    pub most: u16,
    pub short: u64,
}

impl From<u16> for XTop {
    /// Every X up to `most`.
    fn from(most: u16) -> Self {
        Self { most, short: 0 }
    }
}

impl XTop {
    /// Whether X = `x` can be paid.
    pub(in crate::control::cast) fn has(&self, x: u16) -> bool {
        x <= self.most && (usize::from(x) >= EACH || self.short >> x & 1 == 0)
    }

    /// With X = `x`, found payable another way, and nothing above it that was not.
    pub(in crate::control::cast) fn with(self, x: u16) -> Self {
        if x <= self.most {
            return self;
        }
        let bit = 1u64.checked_shl(u32::from(x)).unwrap_or(0);
        Self {
            most: x,
            short: self.short & !bit,
        }
    }
}

/// The modifiers of the spell on the stack at each X under the `n` from which they stay, and at that
/// one, with the most that targets legal at that X can take off ([`eased::ahead`]).
pub(in crate::control::cast) struct ByX {
    n: u8,
    /// The X that the targets, the legs and the rules against casting allow, a bit each.
    can: u64,
    at: [Mods; EACH],
}

impl ByX {
    /// The modifiers at X = `x`.
    pub(in crate::control::cast) fn at(&self, x: u8) -> Mods {
        let at = self.at.get(usize::from(x.min(self.n)));
        at.copied().unwrap_or_default()
    }

    /// The modifiers at X = `n` and above.
    pub(in crate::control::cast) fn top(&self) -> Mods {
        self.at(self.n)
    }

    /// Each allowed X under `n` and the least one from `n` on, past which the price only rises.
    pub(in crate::control::cast) fn each(&self) -> impl Iterator<Item = u8> {
        let can = |x: &u8| self.can >> x & 1 != 0;
        let high = (self.n..EACH as u8).find(can);
        (0..self.n).filter(can).chain(high)
    }
}

/// [`ByX`] for the `spell` `o` cast in frame `f`, its X not announced yet; `None` when no target can
/// make it cost less. `kicked`: as if a kicker were paid.
#[inline]
pub(in crate::control::cast) fn by_x<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, o): (FrameRef, ObjRef),
    spell: &Spell<'_>,
    kicked: bool,
) -> Result<Option<ByX>, StepError> {
    if spell.x == 0 {
        return Ok(None);
    }
    let Some(ahead) = eased::ahead(cx, (f, o), spell, kicked)? else {
        return Ok(None);
    };
    let seat = controller(cx.g, o);
    let mut out = ByX {
        n: ahead.steady(),
        can: x::under(cx, spell, (o.slot, seat, 0), kicked)?,
        at: [Mods::default(); EACH],
    };
    for (x, m) in (0..=out.n).zip(out.at.iter_mut()) {
        *m = at_total_with(cx, (f, o), Some(&ahead.at(x.into())))?;
    }
    Ok(Some(out))
}

/// The X up to `hi` that `pays` says can be paid, the modifiers given with it: `top` for all, or
/// as `by` has them. `pays` holds for no X above one it refuses at the same modifiers.
pub(in crate::control::cast) fn most(
    by: Option<&ByX>,
    hi: u16,
    top: &Mods,
    pays: impl Fn(u16, &Mods) -> bool,
) -> XTop {
    let first = by.map_or(0, |b| u16::from(b.n));
    let mut short = 0u64;
    let mut below = None;
    for (x, m) in by.iter().flat_map(|b| (0..first).zip(&b.at)) {
        if pays(x, m) {
            below = Some(x);
        } else {
            short |= 1 << x;
        }
    }
    if first != 0 && (hi < first || !pays(first, top)) {
        return XTop {
            most: below.unwrap_or(0),
            short,
        };
    }
    let (mut lo, mut hi) = (first, hi);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if pays(mid, top) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    XTop { most: lo, short }
}

/// The least X from `from` on that `top` has and the targets, the legs and the rules against
/// casting allow (CR 601.2b, 601.2c).
pub(in crate::control::cast) fn next<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (spell, slot, seat, alt): (&Spell<'_>, u16, u8, bool),
    top: XTop,
    from: u16,
) -> Result<Option<u16>, StepError> {
    for v in (from..=top.most).filter(|&v| top.has(v)) {
        if x::allows(cx, spell, (slot, seat, 0), v, alt)? {
            return Ok(Some(v));
        }
    }
    Ok(None)
}

/// Lists each X of [`next`]; false, with nothing listed, when there is none.
#[cold]
#[inline(never)]
pub(in crate::control::cast) fn list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    of: (&Spell<'_>, u16, u8, bool),
    top: XTop,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let (mut from, mut any) = (0, false);
    while let Some(v) = next(cx, of, top, from)? {
        any = true;
        if !sink.push(code(class::CHOOSE, u32::from(v))) {
            break;
        }
        from = v + 1;
    }
    Ok(any)
}
