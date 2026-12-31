//! `gx-core::control::activate::costs::outer`: the source an enclosing activation
//! keeps for its own cost (CR 118.3, 601.2g, 602.2b).
//!
//! A mana ability activated while another ability's cost is paid has cost legs of its
//! own, and a leg that gives up an object it chooses must not take the source the
//! enclosing ability still has to tap or sacrifice: once spent, that cost cannot be
//! paid (CR 118.3) and the activation could only be rolled back. A leg that only taps
//! what it chooses may take a source the enclosing cost does not tap: mana abilities
//! come first (CR 601.2g, 602.2b), and a tapped permanent can still be sacrificed,
//! exiled or returned (601.2h). [`Outer::refuses`] is the one place that says which.

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::{Ctx, FrameKind, FrameRef, GameStore};
use super::super::{Bar, Met};
use super::{OBJ, needs_self};

/// A permanent a cost leg may not take, for a cost that still needs it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Outer {
    slot: u16,
    /// That cost taps it, or it is gone: a tap leg may not take it either.
    tapped: bool,
    /// What that cost takes because it gave the ability (CR 113.10, 201.5a), or [`NOTHING`]: tapped or
    /// not it can be given up, so a tap leg may take it.
    giver: u16,
}

/// No permanent.
const NOTHING: u16 = u16::MAX;

impl Outer {
    /// It, as a source that its own cost taps: no other cost may tap it.
    pub(in super::super) const fn untapped(self) -> Self {
        Self {
            tapped: true,
            ..self
        }
    }

    /// The source of `ab` in `slot` when `ab` needs it for its own cost: `{T}`, or a
    /// sacrifice or move of it as "this", or counters on it. A cost that also taps what it chooses keeps the
    /// source from tap legs too: they would compete with its own leg for it, which the
    /// walks do not count (CR 118.3).
    pub(in super::super) fn source(ab: &Ability<'_>, slot: u16) -> Option<Self> {
        // Engine point (CR 118.3): wrong, its own tap leg is not looked at.
        let taps = |k| {
            (matches!(k, leg::TAP_UNTAPPED | spell_legs::TAP_UNTAPPED_X)
                || spell_legs::taps_power(k))
                && !gx_state::mutant::on("outer-tap-leg-unread")
        };
        (ab.tap || needs_self(ab)).then(|| Self {
            slot,
            tapped: ab.tap || ab.costs.iter().any(|l| taps(l.kind)),
            giver: NOTHING,
        })
    }

    /// [`Self::source`] of the ability `ab` of the `Activate` frame `f`, with what its cost takes because it
    /// gave the ability.
    #[inline]
    pub(in super::super) fn of_frame<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
        (ab, slot): (&Ability<'_>, u16),
    ) -> Option<Self> {
        let own = Self::source(ab, slot);
        // Engine point (CR 118.3, 201.5a): wrong, what gave the ability can be given up for its mana.
        if !gx_prog::spell::takes_giver(ab.costs) || gx_state::mutant::on("outer-giver-offered") {
            return own;
        }
        let giver = ObjRef::from_u32(super::grant::of_frame(cx, f));
        let there = cx.g.regions().slots.get(usize::from(giver.slot));
        if there.is_none_or(|s| s.incarnation != giver.incarnation) {
            return own;
        }
        let none = Self {
            slot: NOTHING,
            tapped: false,
            giver: NOTHING,
        };
        Some(Self {
            giver: giver.slot,
            ..own.unwrap_or(none)
        })
    }

    /// The permanent in `slot`, for no leg at all.
    pub(in super::super) const fn gone(slot: u16) -> Self {
        Self {
            slot,
            tapped: true,
            giver: NOTHING,
        }
    }

    /// The permanent itself.
    pub(in super::super) const fn slot(self) -> u16 {
        self.slot
    }

    /// The source, when a leg that taps what it chooses may take it.
    pub(in super::super) fn to_tap(self) -> Option<u16> {
        (self.slot != NOTHING && !self.refuses(usize::from(self.slot), true)).then_some(self.slot)
    }

    /// This source kept from every leg, when a tap leg may take it and some leg of
    /// `met`'s walk looked at it: to leave it untapped is one more way to pay.
    pub(in super::super) fn untouched(self, met: &Met) -> Option<Self> {
        // Engine point (CR 601.2g): wrong, the walk that may tap it decides alone.
        let helper = gx_state::mutant::on("outer-source-always-a-helper");
        let looked = self.slot != NOTHING && met.took_slot(self.slot);
        (!self.tapped && looked && !helper).then_some(self.untapped())
    }

    /// Whether a leg that taps what it chooses (`taps`), or gives it up another way,
    /// may not take the permanent in `slot` (module doc).
    #[inline(always)]
    pub(in super::super) fn refuses(self, slot: usize, taps: bool) -> bool {
        // Engine point (CR 601.2h): wrong, what is to be sacrificed cannot be tapped first.
        usize::from(self.slot) == slot
            && (!taps || self.tapped || gx_state::mutant::on("outer-source-never-tapped"))
            || !taps && usize::from(self.giver) == slot
    }
}

/// The source of the `Activate` frame under `f` when `ab`, the ability of `f`, is a mana
/// ability paying for it and that frame's ability needs its source later
/// ([`Outer::source`]). `None` for anything else.
pub(super) fn reserved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ab: &Ability<'_>,
) -> Option<Outer> {
    // Engine point (CR 118.3, 601.2g): the enclosing ability's source may be given up.
    if !ab.mana || gx_state::mutant::on("outer-source-offered") {
        return None;
    }
    let outer = cx
        .frame(f.below)
        .filter(|p| p.kind == FrameKind::Activate)?;
    let theirs = super::super::frame_ability(cx, outer)?;
    let src = ObjRef::from_u32(cx.read(outer.at as usize + OBJ, 4) as u32);
    Outer::of_frame(cx, outer, (&theirs, src.slot))
}

/// Whether mana ability `ab` of the permanent in `slot` can be activated only by a tap of the
/// source that the cost being paid under `bar` gives up (CR 601.2g, 602.2b).
#[cold]
#[inline(never)]
pub(in super::super) fn only_taps_given<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    bar: &Bar,
) -> bool {
    let kept = bar.outer_reserved().map(Outer::untapped);
    bar.given().is_some() && !super::payable_without(cx, seat, slot, ab, (kept, None), 0)
}

/// How many payments further out are read ([`further`]): a mana ability, the one it pays for
/// and the play around that. Windows nest no deeper (`afford::fed`).
const DEEP: usize = 2;

/// The sources that the payments around the one frame `f` pays for still need, from the inside
/// out: a mana ability that costs mana is paid inside a payment, and so on (CR 118.3, 601.2g,
/// 602.2b, 605.3a), each with whether its own cost has `{T}`. [`reserved`] is the innermost. Empty
/// where no mana ability is being paid for.
pub(in super::super) type Further = [Option<(Outer, bool)>; DEEP];

/// See [`Further`]: those around the payment of `f`, an `Activate` frame. For `leg`, a leg of an
/// ability of the permanent in that slot, the one next to a leg of `f` itself is left to
/// [`reserved`], and a leg of another ability has none unless `f` stands in its own mana window:
/// elsewhere the walk is of the payment around it, whose own legs may take its source.
pub(in super::super) fn further<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: Option<FrameRef>,
    leg: Option<(u16, &Leg)>,
) -> Further {
    let mut out = [None; DEEP];
    let mut inner = f.filter(|f| f.kind == FrameKind::Activate);
    for i in 0..DEEP {
        let Some(f) = inner else { break };
        let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Activate) else {
            break;
        };
        // Only a mana ability is activated while another cost is paid.
        let Some(ours) = super::super::frame_ability(cx, f).filter(|ab| ab.mana) else {
            break;
        };
        // Engine point (CR 118.3): wrong, only the payment next to it is read.
        if gx_state::mutant::on("outer-source-one-payment-deep") {
            break;
        }
        let src = |cx: &mut Ctx<'_, '_, J, L, G, C>, f: FrameRef| {
            ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32).slot
        };
        let at = src(cx, f);
        let own = i == 0 && leg.is_some_and(|(me, l)| me == at && ours.costs.contains(l));
        if i == 0 && leg.is_some() && !own && f.pc != super::super::stage::MANA {
            break;
        }
        if let Some(theirs) = super::super::frame_ability(cx, p)
            && let Some(o) = out.get_mut(i).filter(|_| !own)
        {
            let of = src(cx, p);
            // A leg of the payment around may take its own source where that cost lets it (`spent`).
            let its = leg.is_some_and(|(me, l)| me == of && theirs.costs.contains(l));
            *o = Outer::of_frame(cx, p, (&theirs, of))
                .filter(|_| !its)
                .map(|s| (s, theirs.tap));
        }
        inner = Some(p);
    }
    out
}

/// Whether mana ability `ab` of the permanent in `slot` can be paid without the
/// source `bar`'s activation keeps for its own cost ([`reserved`]): a payment window
/// lists no ability whose cost has only that one object to give up (CR 118.3).
pub(in super::super) fn spares_outer<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    bar: &Bar,
) -> bool {
    match bar.outer_reserved() {
        // Engine point (CR 118.3): the kept source counts as a candidate.
        Some(kept) if !ab.costs.is_empty() && !gx_state::mutant::on("outer-source-counted") => {
            super::payable_without(cx, seat, slot, ab, (Some(kept), None), 0)
        }
        _ => true,
    }
}
