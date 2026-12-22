//! `gx-core::control::activate::potential::legs::held`: the hand cards a mana
//! ability's cost may not take, given what the mana is for (CR 601.2a, 601.2g-h,
//! 602.2b, 118.3, 118.10).
//!
//! [`reserved`] is the one place that answers it, for every walk with a leg that
//! discards or exiles hand cards. What the mana is for is either being asked
//! about before it begins, which the asker writes in `Env::hand_for`, or already
//! open on the frame stack:
//!
//! - **A cast** keeps the card being cast while it is still in the hand: it is on
//!   the stack before any mana ability is activated (CR 601.2a). In its frame the
//!   card has left, and none is kept for it.
//! - **A cost that itself takes hand cards** (a spell's additional or alternative
//!   cost, an activation cost) is paid after the mana (CR 601.2h), so as many of
//!   the cards that can pay it are kept as it takes ([`Held::room`]).
//! - **An ability or special action worked from the hand** keeps its own card.
//! - **Anything else** (an ability of a permanent, a cost an effect asks for, an
//!   attack or block cost) keeps nothing.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::{Ctx, GameStore, StepError};
use super::kinds::{bit, is_hand_leg, set_bit};
use super::{Met, Pools, SLOT_WORDS, bits, mark_taken};
use crate::control::activate::{costs, frame_ability, xcost};
use crate::control::{FrameKind, cast};

/// What a potential walk's hand legs make mana for (`Env::hand_for`): a word,
/// written for every cast a listing tests.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control) enum HandFor {
    /// What the frame stack has open, if anything.
    Frame,
    /// The cast of the card in `slot` as `face`, not begun.
    Cast { slot: u16, face: u8 },
    /// `Env::hand_kept`, for a play of the object in this slot, not begun: an
    /// activation, a special action, or a cast with a cost of the way it is
    /// cast ([`cast_with`]).
    Kept(u16),
}

impl HandFor {
    /// Whether the play asked about is of the object in `slot`.
    pub(in crate::control) fn is_of(self, slot: u16) -> bool {
        matches!(self, Self::Cast { slot: s, .. } | Self::Kept(s) if s == slot)
    }
}

/// The hand cards a walk leaves for what its mana is for.
#[derive(Clone, Copy)]
pub(in crate::control) struct Held {
    /// The card being cast or worked from the hand: no leg takes it.
    card: Option<u16>,
    /// How many of `among` the cost takes.
    n: u16,
    /// The objects that can pay the cost, without `card`.
    among: [u32; SLOT_WORDS],
}

/// Whether leg kind `k` takes, or needs there, a card of the payer's hand.
pub(in crate::control) const fn wants_hand(k: u8) -> bool {
    matches!(
        k,
        leg::DISCARD
            | leg::DISCARD_RANDOM
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::PUT_FROM_HAND_TOP
            | spell_legs::BEHOLD
    )
}

impl Held {
    const NONE: Self = Self {
        card: None,
        n: 0,
        among: [0; SLOT_WORDS],
    };
    fn some(self) -> Option<Self> {
        (self.card.is_some() || self.n > 0).then_some(self)
    }
    /// Keeps what `h` keeps too.
    fn add(&mut self, h: Self) {
        self.card = self.card.or(h.card);
        self.n = self.n.saturating_add(h.n);
        self.among
            .iter_mut()
            .zip(h.among)
            .for_each(|(a, b)| *a |= b);
    }
    /// How many of `cands` legs may still take once they took `taken`, so that
    /// `n` of the cards that can pay the cost are left for it.
    pub(super) fn room(&self, cands: &[u32; SLOT_WORDS], taken: &[u32; SLOT_WORDS]) -> u16 {
        let (mut free, mut shared, mut left) = (0u32, 0u32, 0u32);
        for ((c, t), a) in cands.iter().zip(taken).zip(&self.among) {
            free += (c & !a).count_ones();
            shared += (c & a).count_ones();
            left += (a & !t).count_ones();
        }
        let spare = left.saturating_sub(u32::from(self.n));
        u16::try_from(free + shared.min(spare)).unwrap_or(u16::MAX)
    }
    /// Whether a leg of the walk `met` looked at a card this keeps: if not, the
    /// walk that keeps it is the same one.
    pub(in crate::control) fn read_by(&self, met: &Met) -> bool {
        self.card.is_some_and(|c| met.saw(c)) || (self.n > 0 && met.looked(&self.among))
    }
}

/// Whether no leg may take the card in `c` at all.
#[inline]
pub(super) fn holds(h: &Option<Held>, c: u16) -> bool {
    h.as_ref().is_some_and(|h| h.card == Some(c))
}

/// How many candidates answer a leg that needs `need`: every one is looked at
/// when `h` keeps some.
#[inline]
pub(super) fn enough(h: &Option<Held>, need: u16) -> u16 {
    if h.is_some() { u16::MAX } else { need }
}

/// `mark_taken` for a leg `h` keeps cards from: the candidates the cost cannot
/// take first, then the ones it can.
pub(super) fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    h: &Option<Held>,
    at: (u8, u16),
    (cands, rem, total): ([u32; SLOT_WORDS], u16, u16),
    pools: &mut Pools,
) -> Result<(), StepError> {
    let Some(h) = h else {
        return mark_taken(cx, at, (cands, rem, total), pools);
    };
    let (mut free, mut shared) = (cands, cands);
    for ((f, s), a) in free.iter_mut().zip(&mut shared).zip(&h.among) {
        (*f, *s) = (*f & !a, *s & a);
    }
    let mut left = rem;
    for set in [free, shared] {
        let take = left.min(bits(&set).count() as u16);
        mark_taken(cx, at, (set, take, take), pools)?;
        left -= take;
    }
    Ok(())
}

/// How many of a leg of `kind`'s `total` candidates `cands` it may take, once
/// legs took `taken` and `h` keeps its own.
#[inline]
pub(super) fn left(
    kind: u8,
    total: u16,
    h: Option<&Held>,
    (cands, taken): (&[u32; SLOT_WORDS], &[u32; SLOT_WORDS]),
) -> u16 {
    let n = h.map_or(total, |h| total.min(h.room(cands, taken)));
    // Engine point (CR 601.2g, 602.2b, 605.3a): wrong, one more card stays in
    // the hand whatever the mana is for.
    if is_hand_leg(kind) && gx_state::mutant::on("hand-leg-keeps-one-more") {
        return n.saturating_sub(1);
    }
    n
}

/// The hand cards the walk being made keeps from `seat`'s legs of `kind`; only
/// one that takes hand cards asks.
#[inline]
pub(super) fn reserved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
) -> Result<Option<Held>, StepError> {
    if is_hand_leg(kind) {
        needed(cx, seat)
    } else {
        Ok(None)
    }
}

/// The hand cards what the mana is for needs, of `seat`'s.
#[cold]
#[inline(never)]
fn needed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Option<Held>, StepError> {
    match cx.env.hand_for {
        HandFor::Frame => open(cx, seat),
        HandFor::Cast { slot, face } => cast_with(cx, seat, (slot, face), None),
        HandFor::Kept(_) => Ok(cx.env.hand_kept),
    }
}

/// [`Held`] for the cast of the card in `slot` as `face`, not begun, whose way
/// of being cast costs `leg` past the face's own additional cost.
pub(in crate::control) fn cast_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    leg: Option<Leg>,
) -> Result<Option<Held>, StepError> {
    let own = cast::additional_leg(cx.env.derive.prog, cx.g, slot, face);
    for_spell(cx, seat, slot, [own, leg])
}

/// Makes `h` what the walks `ask` makes keep, for a play of the object in
/// `slot` not begun, and gives back its answer.
#[cold]
#[inline(never)]
pub(in crate::control) fn keeping<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    T,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, h): (u16, Option<Held>),
    ask: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> T,
) -> T {
    let was = (cx.env.hand_for, cx.env.hand_kept);
    cx.env.hand_for = HandFor::Kept(slot);
    cx.env.hand_kept = h;
    let ok = ask(cx);
    (cx.env.hand_for, cx.env.hand_kept) = was;
    ok
}

/// Whether what is asked about keeps a card some leg of the walk `met` looked
/// at, so that its supply is another walk's.
pub(in crate::control) fn differs<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    met: &Met,
) -> Result<bool, StepError> {
    Ok(met.looked_any() && needed(cx, seat)?.is_some_and(|h| h.read_by(met)))
}

/// [`Held`] of the spell or ability whose payment is open: the frame on top, or
/// the one the mana abilities above it pay for (CR 605.3a). The hand cards the
/// cost of such a mana ability itself takes are kept too.
fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Option<Held>, StepError> {
    let (mut at, mut all) = (cx.top(), Held::NONE);
    while let Some(f) = at.take() {
        let (h, below) = match f.kind {
            FrameKind::Cast => {
                let (o, by) = cast::frame_spell_of(cx, f);
                if by != seat {
                    break;
                }
                let l = cast::costs::cost_leg(cx, f, o);
                (for_spell(cx, seat, o.slot, [l, None])?, None)
            }
            FrameKind::Activate => {
                let (who, src) = costs::payer(cx, f);
                let Some(ab) = frame_ability(cx, f).filter(|_| who == seat) else {
                    break;
                };
                let h = xcost::at_costs(cx, f, &ab, |cx, ab| for_ability(cx, seat, src, ab))?;
                (h, ab.mana.then_some(f.below))
            }
            _ => break,
        };
        if let Some(h) = h {
            all.add(h);
        }
        at = below.and_then(|b| cx.frame(b));
    }
    Ok(all.some())
}

fn in_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Option<u16> {
    let s = cx.g.regions().slots.get(usize::from(slot))?;
    (s.zone == zone::hand(usize::from(seat))).then_some(slot)
}

/// [`Held`] for the spell of the card in `slot`, whose costs take `legs`.
fn for_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    legs: [Option<Leg>; 2],
) -> Result<Option<Held>, StepError> {
    let mut h = Held::NONE;
    // Engine point (CR 601.2a): wrong, the card being cast pays for its own mana.
    if !gx_state::mutant::on("hand-leg-takes-the-card-cast") {
        h.card = in_hand(cx, seat, slot);
    }
    for l in legs.into_iter().flatten().filter(|l| wants_hand(l.kind)) {
        let incarnation = cx.g.regions().slots.get(usize::from(slot));
        let o = ObjRef {
            slot,
            incarnation: incarnation.map_or(0, |s| s.incarnation),
        };
        h.n = h.n.saturating_add(l.n);
        cast::costs::each(cx, o, seat, &l, |c| {
            set_bit(&mut h.among, c.slot);
            true
        })?;
    }
    Ok(kept(h))
}

/// [`Held`] for ability `ab` of the object in `slot` (CR 602.2b): its source,
/// when it is a card in the hand, and the hand cards its cost takes.
pub(in crate::control) fn for_ability<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<Held>, StepError> {
    let mut h = Held::NONE;
    // Engine point (CR 116.2h, 118.3): wrong, the hand card an ability or a
    // special action is worked from pays for its own mana.
    if !gx_state::mutant::on("hand-leg-takes-the-card-worked") {
        h.card = in_hand(cx, seat, slot);
    }
    let who: costs::Who = (seat, slot, costs::removes_self(ab), None, None);
    for l in ab.costs.iter().filter(|l| wants_hand(l.kind)) {
        let mut set = [0u32; SLOT_WORDS];
        if l.kind == leg::DISCARD_RANDOM {
            let r = cx.g.regions();
            let hand = zone::hand(usize::from(seat));
            for &c in zone::segment(r.order, r.zones, r.index, hand) {
                set_bit(&mut set, c);
            }
        } else {
            cx.pull(gx_view::derive::ViewId::Chars)?;
            costs::each_unordered(cx, l, who, |c| {
                set_bit(&mut set, c);
                true
            });
        }
        // The leg that takes the source itself (cycling) is `card`'s.
        let own = bit(&set, slot) && set.iter().map(|w| w.count_ones()).sum::<u32>() == 1;
        if own && h.card.is_some() {
            continue;
        }
        h.n = h.n.saturating_add(l.n);
        h.among.iter_mut().zip(set).for_each(|(a, s)| *a |= s);
    }
    Ok(kept(h))
}

/// `h`, without its card among the cost's.
fn kept(mut h: Held) -> Option<Held> {
    if let Some(c) = h.card {
        super::kinds::clear_bit(&mut h.among, c);
    }
    // Engine point (CR 118.3, 118.10, 601.2h): wrong, a card the cost takes also
    // pays for mana.
    if gx_state::mutant::on("hand-leg-takes-the-cost-card") {
        h.n = 0;
    }
    h.some()
}
