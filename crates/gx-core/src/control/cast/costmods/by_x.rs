//! `gx-core::control::cast::costmods::by_x`: the price of a spell with `{X}` that differs with X by
//! more than X itself: a cost modifier reads its mana value, in which X counts, or a target can
//! make it cost less, and X says which are legal (CR 202.3e, 601.2c, 601.2f). So does what may pay for it:
//! restricted mana can be for spells of some mana value alone (CR 106.6).
//!
//! A higher X can then cost less than a lower one ("spells with mana value 5 or greater cost {1}
//! less"), and a price asked at one X says nothing of the next. From some X on ([`steady`],
//! `eased::Ahead::steady`) nothing changes but X, and the total rises with it again. Each X below
//! it is priced by itself, in the listing ([`listed`]) and for the highest X ([`most`]); the ones
//! between that cannot be paid are not offered ([`XTop::has`]). What a target adds to the cost is
//! asked at each X too, with the targets legal at that X (`taxed::whole`).
//!
//! Cost: one compare for a spell without `{X}`, and one read of the modifiers for one with it.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md) "X max".

use gx_prog::filter::atom;
use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::candidates::feasible::x;
use super::super::{Listing, controller, total, x_leg};
use super::taxed::{Way, listing_refuses};
use super::{Active, MAX_ACTIVE, PayOpt, at_total_with, eased, pays_as};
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

    /// Each X of `self` or of `other`.
    pub(in crate::control::cast) fn or(self, other: Self) -> Self {
        let above = |most: u16| (!0u64).checked_shl(u32::from(most) + 1).unwrap_or(0);
        let not = |t: Self| t.short | above(t.most);
        let most = self.most.max(other.most);
        Self {
            most,
            short: not(self) & not(other) & !above(most),
        }
    }

    /// With X = `x`, found payable another way.
    pub(in crate::control::cast) fn and(mut self, x: u16) -> Self {
        self.short &= !1u64.checked_shl(u32::from(x)).unwrap_or(0);
        self.with(x)
    }

    /// With X = `x`, found payable another way or not known, and nothing above it that was not.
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

/// Engine point (CR 601.2c, 601.2f, wrong): what a target adds is not asked while the price differs
/// with X.
pub(super) fn tax_unread() -> bool {
    gx_state::mutant::on("x-price-target-tax-unread")
}

/// The X under [`EACH`] that a cast may announce, a bit each: those its targets, its legs and the
/// rules against casting allow, up to the most its additional cost can pay for (CR 601.2b, 601.2c,
/// 107.3a). `least`: the lowest that the targets allow, which the cost of a listed cast has.
#[derive(Clone, Copy)]
pub(super) struct Allowed {
    can: u64,
    least: u8,
}

impl Allowed {
    pub(super) fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        spell: &Spell<'_>,
        (slot, seat): (u16, u8),
        kicked: bool,
    ) -> Result<Self, StepError> {
        let can = x::under(cx, spell, (slot, seat, 0), kicked)?;
        let least = can.trailing_zeros() as u8;
        let s = cx.g.regions().slots.get(usize::from(slot));
        let incarnation = s.map_or(0, |s| s.incarnation);
        let mut most = EACH as u16;
        // Engine point (CR 107.3a, 601.2h, wrong): an X that is also paid in life or cards is priced
        // in mana alone.
        if x_leg::announces(cx.g, cx.env.derive.prog, slot)
            && !gx_state::mutant::on("x-price-leg-unread")
        {
            most = x_leg::most(cx, ObjRef { slot, incarnation }, seat);
        }
        let over = u32::from(most.saturating_add(1));
        let can = can & !(!0u64).checked_shl(over).unwrap_or(0);
        Ok(Self { can, least })
    }

    /// Of these, those at which the targets are legal too, a bit each in `legal`.
    pub(super) fn at(mut self, legal: u64) -> Self {
        self.can &= legal;
        self
    }

    pub(super) fn none(&self) -> bool {
        self.can == 0
    }

    fn has(&self, x: u8) -> bool {
        self.can.checked_shr(x.into()).unwrap_or(0) & 1 != 0
    }

    /// Each one under `n`, and the least from `n` on, past which the price only rises.
    fn each(self, n: u8) -> impl Iterator<Item = u8> {
        // Engine point (CR 601.2c, wrong): an X that leaves no legal target pays for the spell.
        let any = gx_state::mutant::on("x-price-at-any-x");
        let has = move |&x: &u8| any || self.has(x);
        (0..n).filter(has).chain((n..EACH as u8).find(has))
    }
}

/// The least X from which a spell of mana value `value` at X = 0, with `per` `{X}`, is priced
/// alike by every row; 0 when no row reads the mana value.
fn steady(active: &Active, prog: &dyn Program, value: u8, per: u8) -> u8 {
    // Engine point (CR 202.3e, wrong): the price is taken to rise with X.
    if per == 0 || !active.by_value(prog) || gx_state::mutant::on("x-price-always-rises") {
        return 0;
    }
    let top = u16::try_from(active.value_bound(prog)).unwrap_or(0);
    let need = top.saturating_sub(value.into()).div_ceil(per.into());
    u8::try_from(need).unwrap_or(u8::MAX).min(EACH as u8 - 1)
}

/// The same for the restricted mana that pays for it (CR 106.6): 0 when no row of the program's table reads a
/// mana value. An X that is paid in objects or life too is left at 0 (a known limit).
fn admits_steady<G: GameStore>(
    g: &mut G,
    (prog, restricted): (&dyn Program, bool),
    (slot, value, per): (u16, u8, u8),
) -> u8 {
    // Engine point (CR 202.3e, wrong): what the spell admits at X = 0 is taken for every X.
    if !restricted || per == 0 || gx_state::mutant::on("restricted-mana-reads-x-as-zero") {
        return 0;
    }
    let atoms = prog
        .mana_only()
        .iter()
        .chain(prog.typed_mana().iter().map(|r| &r.of_type))
        .filter_map(|r| r.spells.as_ref());
    let atoms = atoms.flat_map(|f| f.atoms.iter().take(usize::from(f.atoms_n)));
    let top = atoms
        .filter(|a| a.kind == atom::MANA_VALUE)
        .fold(0i16, |top, a| top.max(a.value.saturating_add(1)));
    let need = u16::try_from(top).unwrap_or(0).saturating_sub(value.into());
    if need == 0 || x_leg::takes(g, prog, slot) {
        return 0;
    }
    u8::try_from(need.div_ceil(per.into())).map_or(EACH as u8 - 1, |n| n.min(EACH as u8 - 1))
}

/// The modifiers of the spell on the stack at each X under the `n` from which they stay, and at that
/// one, with the most that targets legal at that X can take off ([`eased::ahead`]).
pub(in crate::control::cast) struct ByX {
    n: u8,
    can: Allowed,
    at: [Mods; EACH],
    /// What restricted mana pays at each (`admit::admit`), where that differs with X.
    admit: Option<[u128; EACH]>,
}

impl ByX {
    /// What restricted mana pays for the spell at X = `x`; `all` where it is the same at each.
    pub(in crate::control::cast) fn admit(&self, x: u16, all: u128) -> u128 {
        let x = usize::from(x.min(self.n.into()));
        let of = self.admit.as_ref().and_then(|a| a.get(x));
        of.copied().unwrap_or(all)
    }

    /// The modifiers at X = `x`.
    pub(in crate::control::cast) fn at(&self, x: u8) -> Mods {
        let at = self.at.get(usize::from(x.min(self.n)));
        at.copied().unwrap_or_default()
    }

    /// The modifiers at any X = `x`.
    pub(in crate::control::cast) fn at_wide(&self, x: u16) -> Mods {
        self.at(u8::try_from(x).unwrap_or(u8::MAX))
    }

    /// The modifiers at X = `n` and above.
    pub(in crate::control::cast) fn top(&self) -> Mods {
        self.at(self.n)
    }

    /// The X from which the modifiers stay.
    pub(in crate::control::cast) fn steady(&self) -> u16 {
        self.n.into()
    }

    /// Whether `top` has an X that may be announced.
    pub(in crate::control::cast) fn some(&self, top: &XTop) -> bool {
        usize::from(top.most) >= EACH
            || (0..top.most as u8 + 1).any(|x| self.can.has(x) && top.has(x.into()))
    }

    /// The X up to `most` that may be announced.
    pub(in crate::control::cast) fn allowed(&self, most: u16) -> impl Iterator<Item = u16> {
        let (can, most) = (self.can, most.min(EACH as u16 - 1) as u8);
        (0..=most).filter(move |&x| can.has(x)).map(u16::from)
    }

    /// Each allowed X under `n` and the least one from `n` on, past which the price only rises.
    pub(in crate::control::cast) fn each(&self) -> impl Iterator<Item = u8> {
        self.can.each(self.n)
    }
}

/// [`ByX`] for the `spell` `o` cast in frame `f`, its X not announced yet; `None` when no modifier
/// reads its mana value and no target can make it cost less. `kicked`: as if a kicker were paid.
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
    let n = if cx.env.has_cost_mods {
        steady_of(cx, o, spell.x)?
    } else {
        0
    };
    let bound = if cx.env.restricted_mana {
        let value = value_of(cx, o)?;
        admits_steady(cx.g, (cx.env.derive.prog, true), (o.slot, value, spell.x))
    } else {
        0
    };
    let n = n.max(bound);
    let ahead = eased::ahead(cx, (f, o), spell, kicked)?;
    if n == 0 && ahead.is_none() {
        return Ok(None);
    }
    let seat = controller(cx.g, o);
    let mut out = ByX {
        n: n.max(ahead.as_ref().map_or(0, eased::Ahead::steady)),
        can: Allowed::of(cx, spell, (o.slot, seat), kicked)?,
        at: [Mods::default(); EACH],
        admit: (bound != 0).then_some([0; EACH]),
    };
    for (x, m) in (0..=out.n).zip(out.at.iter_mut()) {
        let taken = ahead.as_ref().map(|a| a.at(x.into()));
        *m = with_x(cx, spell, x, |cx| at_total_with(cx, (f, o), taken.as_ref()))?;
    }
    for (x, a) in (0..=out.n).zip(out.admit.iter_mut().flatten()) {
        *a = with_x(cx, spell, x, |cx| crate::control::admit::admit(cx, f))?;
    }
    Ok(Some(out))
}

/// The [`steady`] X of the spell `o` on the stack.
#[inline(never)]
fn steady_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    per: u8,
) -> Result<u8, StepError> {
    let caster = controller(cx.g, o);
    let mut active = Active::NONE;
    Active::collect(cx, caster, &mut active)?;
    let value = value_of(cx, o)?;
    Ok(steady(&active, cx.env.derive.prog, value, per))
}

/// The mana value of the spell `o` on the stack, its X not announced yet.
fn value_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<u8, StepError> {
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    Ok(gx_view::chars::get(&v, usize::from(o.slot)).map_or(0, |e| e.mana_value))
}

/// What `ask` says with X = `x` in the mana value of `spell` (CR 202.3e).
pub(in crate::control::cast) fn with_x<
    'd,
    'e,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    T,
>(
    cx: &mut Ctx<'d, 'e, J, L, G, C>,
    spell: &Spell<'_>,
    x: u8,
    ask: impl FnOnce(&mut Ctx<'d, 'e, J, L, G, C>) -> Result<T, StepError>,
) -> Result<T, StepError> {
    let was = cx.x_value;
    // Engine point (CR 202.3e, wrong): what the total is at X = 0 is taken for every X.
    if !gx_state::mutant::on("target-tax-value-without-x") {
        cx.x_value = x.saturating_mul(spell.x);
    }
    let out = ask(cx);
    cx.x_value = was;
    out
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

/// [`super::pays`] for a spell with `{X}` whose mana value a modifier reads: whether some X can be
/// paid ([`at_each`]). `None` when no modifier does.
#[inline]
pub(in crate::control::cast) fn listed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    how: (PayOpt, Option<Pips>, bool),
) -> Result<Option<bool>, StepError> {
    if memo.active.is_none() {
        Active::collect(cx, seat, memo.active.insert(Active::NONE))?;
    }
    if listed_steady(cx, memo.active.as_ref(), (slot, card, face), spell.x) == 0 {
        return Ok(None);
    }
    let kicked = how.0.branch == eased::Branch::Kicked;
    let can = Allowed::of(cx, spell, (slot, seat), kicked)?;
    at_each(cx, memo, seat, (slot, card, face), spell, how, &can).map(Some)
}

/// The X from which the price of the card and face `at`, not cast yet, and what may pay for it stay.
fn listed_steady<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: Option<&Active>,
    (slot, card, face): (u16, u16, u8),
    per: u8,
) -> u8 {
    let prog = cx.env.derive.prog;
    let value = prog.face(card, face).mana_value;
    let bound = admits_steady(cx.g, (prog, cx.env.restricted_mana), (slot, value, per));
    active.map_or(0, |a| steady(a, prog, value, per)).max(bound)
}

/// Whether `seat` can pay for `spell` at one of the X in `can`, each priced with the mana value it
/// gives (CR 202.3e, 601.2f), and with what its targets add to the cost there.
#[inline(never)]
pub(super) fn at_each<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    how: (PayOpt, Option<Pips>, bool),
    can: &Allowed,
) -> Result<bool, StepError> {
    let n = listed_steady(cx, memo.active.as_ref(), at, spell.x);
    // Engine point (CR 601.2c, wrong): an X above the one from which the price rises is not asked.
    let end = if gx_state::mutant::on("x-price-no-higher-x") {
        n + 1
    } else {
        EACH as u8
    };
    for x in (0..end).filter(|&x| can.has(x)) {
        let mut with = *spell;
        let up = x.saturating_sub(can.least).saturating_mul(spell.x);
        with.cost = total::with_generic(spell.cost, up);
        let (paid, taxed) = with_x(cx, spell, x, |cx| {
            let paid = pays_as(cx, memo, seat, at, &with, how)?;
            let taxed = paid && n != 0 && taxed_out(cx, memo, seat, at, &with, (how.0, x))?;
            Ok((paid, taxed))
        })?;
        if paid && !taxed {
            return Ok(true);
        }
        // A higher X costs more from here on, but it can have a target that adds less.
        if x >= n && !(taxed && x::needs(cx, spell, at.0, false)) {
            break;
        }
    }
    Ok(false)
}

/// Whether no targets of `spell` legal at X = `x` add a cost that can be paid at that X, which is in
/// its cost (CR 601.2c, 601.2f, 601.2h).
fn taxed_out<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    (opt, x): (PayOpt, u8),
) -> Result<bool, StepError> {
    if tax_unread() {
        return Ok(false);
    }
    let branch = match opt.branch {
        eased::Branch::Printed => 0,
        eased::Branch::Alternative => 1,
        eased::Branch::Kicked => 2,
        eased::Branch::Any => return Ok(false),
    };
    let way = Way {
        command: opt.command,
        branch,
        printed_cost: opt.printed_cost,
        mode: opt.mode,
        x: Some(x),
    };
    // The search counts what each target changes itself.
    let hits = memo.active.as_ref().map(|a| a.hits);
    if let Some(a) = memo.active.as_mut() {
        a.hits = [0; MAX_ACTIVE];
    }
    let no = listing_refuses(cx, memo, (seat, slot, card, face), spell, way);
    if let Some((a, hits)) = memo.active.as_mut().zip(hits) {
        a.hits = hits;
    }
    let no = no?;
    if no && opt.printed_cost && !opt.command && memo.get_paid(card, face) == Some(true) {
        memo.note_paid(card, face, false);
    }
    Ok(no)
}
