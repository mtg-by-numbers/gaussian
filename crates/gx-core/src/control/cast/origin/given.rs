//! `gx-core::control::cast::origin::given`: casting a card from its owner's
//! graveyard by an ability it was given: flashback at the card's own mana cost (CR
//! 702.34a, 113.10, 118.9), retrace, jump-start, or a permission at its own cost
//! (CR 702.81a, 702.133a, 601.3). The last three leave the cost to the card, so each
//! face it is cast as from a hand is offered, for any cost of that face ([`ways`]);
//! the cards that print retrace or jump-start are listed here too.
//!
//! A spell or a static gives the card the ability (CR 613.1f), so it is read
//! from the card's own characteristics as the cast begins
//! (`GrantedStatic::casting`) and never again: on the stack the card is a new
//! object without the ability (CR 400.7), and the cast-as mode [`CAST_AS`] says
//! what it was cast for. A card that prints flashback as well has both offers.
//!
//! Listed as `operand(slot, FACE + face, YARD)`, rewritten by [`begin`]: face 0,
//! or a half of a split card at that half's cost and timing (CR 709.3a).
//! `leave_to_slot` exiles the spell however it leaves the stack.
//!
//! Cost: a program that gives no such ability answers from one bit.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::Casting;
use gx_prog::spell::{Leg, leg};
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::ce::part::layout;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::super::{Listing, UNCASTABLE, Way, costs, facedown, operand, required_cost};
use super::top_permit::faces::others;
use super::{
    JUMP_START, RETRACE, YARD, jumpstart, own_ways, own_ways_of, printed_testable, retrace,
    turn_permit,
};
use crate::control::activate::costs::Apart;
use crate::control::{Ctx, FrameRef, GameStore, StepError, player_rules};
use crate::legal::{Sink, class, code};

pub(in crate::control::cast) mod costed;

/// The first face nibble under [`YARD`] of such a cast: the face is added to it.
pub(super) const FACE: u8 = 4;

/// The cast-as mode of a spell cast with a given flashback for its mana cost.
pub const CAST_AS: u8 = 27;

/// Rewrites `(FACE + face, YARD)` into `face` with mode [`CAST_AS`]; leaves
/// every other pair unchanged.
pub(in crate::control) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    match face {
        FACE..=6 if cast_as == YARD => (face - FACE, CAST_AS),
        _ => (face, cast_as),
    }
}

/// Whether some object may be given a flashback now; `chars` is pulled when the
/// program can give one.
pub(super) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let prog = cx.env.derive.prog;
    player_rules::can_give(prog)
        && cx.pull(ViewId::Chars).is_ok()
        && player_rules::given(prog, &cx.d.view())
}

/// Whether the card in `slot` was given a way to be cast that `is` one asked about. `chars` is pulled.
pub(super) fn has(
    prog: &dyn Program,
    v: &View<'_>,
    slot: u16,
    is: impl Fn(&Casting) -> bool,
) -> bool {
    let (head, n) = chars::grants_at(v.chars, usize::from(slot));
    n != 0
        && chars::granted_routines(v.chars_spill, head, n).any(|r| {
            prog.granted_static(r)
                .and_then(|g| g.casting)
                .is_some_and(&is)
        })
}

/// Pushes the casts of `(slot, card)`, in `seat`'s graveyard, with the flashback
/// it was given; `false` when the sink is full.
pub(super) fn push<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    if !any(cx) || !has(cx.env.derive.prog, &cx.d.view(), slot, own_cost_flashback) {
        return true;
    }
    let prog = cx.env.derive.prog;
    // CR 709.3: a split card is cast as one of its halves.
    let faces = if prog.layout(card) == layout::SPLIT {
        1..=2
    } else {
        0..=0
    };
    for face in faces {
        let printed = prog.face(card, face);
        // CR 118.6: a card with no mana cost has none to pay.
        if printed.no_cost || printed.types & UNCASTABLE != 0 {
            continue;
        }
        let Some(spell) = prog.spell(card, face) else {
            continue;
        };
        memo.way = Some(Way::Yard(FACE + face, YARD));
        cx.given_flashback = true;
        let ok = printed_testable(cx, seat, (slot, card), &spell, memo, true, face);
        cx.given_flashback = false;
        memo.way = None;
        if ok.unwrap_or(false) && !sink.push(code(class::CAST, operand(slot, FACE + face, YARD))) {
            return false;
        }
    }
    true
}

/// A flashback for the card's own mana cost; one for a written cost is [`costed`]'s.
fn own_cost_flashback(c: &Casting) -> bool {
    // Engine point (CR 702.34a): wrong, a written one is offered at the mana cost too.
    c.flashback_keyword()
        && (!c.given() || gx_state::mutant::on("given-flashback-written-cost-at-mana-cost"))
}

/// A way to cast a card: its cast-as mode, the test of the ability, and the face nibbles of the card's
/// printed face and of its face 1.
type Discard = (u8, fn(&Casting) -> bool, [u8; 2]);

/// The two ways that ask for a card of the hand besides the card's own cost.
const DISCARDS: [Discard; 2] = [
    (RETRACE, Casting::retrace, [retrace::FACE, retrace::OTHER]),
    (
        JUMP_START,
        Casting::jump_start,
        [jumpstart::FACE, jumpstart::OTHER],
    ),
];

/// What the cast-as mode `mode` asks for besides the card's own cost (CR 702.81a, 702.133a).
pub(in crate::control::cast) fn beside(mode: u8) -> Option<Leg> {
    match mode {
        RETRACE => Some(retrace::land_leg()),
        JUMP_START => Some(jumpstart::DISCARD_CARD),
        _ => None,
    }
}

/// Whether the way `way` asks for a card of the hand ([`beside`]).
pub(super) fn discards_too(way: Option<Way>) -> bool {
    let named = |f, m| crate::control::cast::question::named(f, m).1;
    matches!(way, Some(Way::Yard(f, m)) if beside(named(f, m)).is_some())
}

/// Whether the card `(slot, card)` in a graveyard has the ability that `is` one asked about, printed or
/// given (CR 113.10).
fn way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, card): (u16, u16),
    is: fn(&Casting) -> bool,
) -> bool {
    chars::casting_active(cx.env.derive.prog, card, 0).any(is) || was_given(cx, slot, is)
}

/// Whether the card in `slot` was given a way to be cast that `is` one asked about.
pub(super) fn was_given<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    is: fn(&Casting) -> bool,
) -> bool {
    any(cx) && has(cx.env.derive.prog, &cx.d.view(), slot, is)
}

/// Whether the card `(slot, card)` may be cast as the cast-as mode `mode`, one of [`DISCARDS`].
pub(in crate::control::cast) fn discards<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u16, u16),
    mode: u8,
) -> bool {
    let of = DISCARDS.iter().find(|d| d.0 == mode);
    of.is_some_and(|&(_, is, _)| way(cx, at, is))
}

/// Pushes the casts of `(slot, card)`, in `seat`'s graveyard, with retrace and with jump-start: as its
/// printed face with `other` false, else as its other faces, whose codes are higher. `false` when the
/// sink is full.
pub(super) fn ways<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    other: bool,
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    let prog = cx.env.derive.prog;
    if other
        && (prog.layout(card) == layout::NORMAL
            || gx_state::mutant::on("given-way-lists-the-printed-face"))
    {
        return true;
    }
    // Nearly every card: it prints no way to be cast, and no rule gives it one.
    if prog.casting(card, 0).is_empty() && !any(cx) {
        return true;
    }
    for (mode, is, [printed, first]) in DISCARDS {
        if !way(cx, (slot, card), is) {
            continue;
        }
        for face in if other { 1..=2 } else { 0..=0 } {
            if other && !others(prog, (card, true)).any(|(_, f, _)| f == face) {
                continue;
            }
            let nibble = if other { first + face - 1 } else { printed };
            memo.way = Some(Way::Yard(nibble, YARD));
            let ok = castable(cx, seat, (slot, card, face), beside(mode), memo);
            memo.way = None;
            if ok.unwrap_or(false) && !sink.push(code(class::CAST, operand(slot, nibble, YARD))) {
                return false;
            }
        }
    }
    true
}

/// Whether an effect would give the card `(slot, card)` a way to be cast that `is` one asked about, once it
/// is turned face down: it is asked about the 2/2 creature card that it is then, with no name and no
/// subtypes, and not about the card's own face, which prints nothing there (CR 601.3e, 702.37c, 708.4).
pub(super) fn given_down<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, card): (u16, u16),
    is: fn(&Casting) -> bool,
) -> bool {
    let prog = cx.env.derive.prog;
    // Engine point (CR 601.3e): wrong, the effect is asked about the face that is up.
    if gx_state::mutant::on("given-way-reads-the-face-under-it") {
        return way(cx, (slot, card), is);
    }
    if !player_rules::can_give(prog)
        || cx.pull(ViewId::Chars).is_err()
        || !chars::has_layer6(&cx.d.view())
    {
        return false;
    }
    let env = &mut *cx.env;
    let at = (usize::from(slot), prog.face_down_profile(card));
    let (g, d) = (&*cx.g, &mut *cx.d);
    chars::face_down_given(g, d, &env.derive.prog, &mut env.derive.work, at, |r| {
        let way = prog.granted_static(r).and_then(|g| g.casting);
        way.is_some_and(&is)
    })
    .unwrap_or(false)
}

/// Whether `seat` may cast the card `(slot, card)`, which has morph or disguise, face down from its
/// graveyard with retrace now: {3} and a land card to discard (CR 702.37c, 702.81a, 118.8). No permanent
/// card is given jump-start.
pub(super) fn face_down<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    if !given_down(cx, (slot, card), Casting::retrace) {
        return false;
    }
    let land = retrace::land_leg();
    let ok = both_paid(cx, (seat, slot), None, &land).unwrap_or(false)
        && memo
            .with_leg(cx, (seat, slot, 0), &land, |cx, memo| {
                Ok(facedown::castable(cx, seat, (slot, card), memo))
            })
            .unwrap_or(false);
    ok && !gx_state::mutant::on("retrace-face-down-unoffered")
}

/// Pushes the casts of `(slot, card)`, in `seat`'s graveyard, as its other faces at their own cost, by a
/// permission the card was given (CR 601.3, 709.3); `false` when the sink is full. A rule of the turn that
/// lists the same cast has listed it.
pub(super) fn own_others<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    let prog = cx.env.derive.prog;
    // CR 702.140a: a permission of the card's own for its mutate cost is for its mutating face, its one other.
    let mutating = || chars::casting_active(prog, card, 0).any(Casting::yard_mutate);
    if prog.layout(card) == layout::NORMAL || !(mutating() || was_given(cx, slot, Casting::yard)) {
        return true;
    }
    for (_, face, mode) in others(prog, (card, true)) {
        if matches!(mode, cast_as::FUSED | super::AFTERMATH)
            || turn_permit::names(cx, seat, (slot, face))
        {
            continue;
        }
        let ok = castable(cx, seat, (slot, card, face), None, memo);
        if ok.unwrap_or(false) && !sink.push(code(class::CAST, operand(slot, face, mode))) {
            return false;
        }
    }
    true
}

/// Whether `seat` may cast face `face` of `(slot, card)` now for any cost of its own, with `more` to pay
/// too (CR 118.6a, 118.8, 601.2b, 601.2f, 601.2g).
fn castable<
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
    more: Option<Leg>,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    if prog.face(card, face).types & UNCASTABLE != 0 {
        return Ok(false);
    }
    let Some(spell) = prog.spell(card, face) else {
        return Ok(false);
    };
    let Some(l) = more else {
        return Ok(own_ways(cx, seat, (slot, card, face), &spell, memo));
    };
    let own = required_cost::additional_leg(prog, cx.g, slot, face);
    let alt = chars::casting_active(prog, card, face).find(|c| c.alternative());
    let printed = both_paid(cx, (seat, slot), own, &l)?;
    let alt = match alt {
        Some(c) => both_paid(cx, (seat, slot), Some(c.alt), &l)?,
        None => false,
    };
    // What the walk does not find is for the judge to say (CR 601.2g).
    memo.with_leg(cx, (seat, slot, face), &l, |cx, memo| {
        Ok(own_ways_of(
            cx,
            seat,
            (slot, card, face),
            &spell,
            memo,
            (printed, alt),
        ))
    })
}

/// The object now in `slot`.
fn here<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> ObjRef {
    let s = cx.g.regions().slots.get(usize::from(slot));
    ObjRef {
        slot,
        incarnation: s.map_or(0, |s| s.incarnation),
    }
}

/// Whether `seat`'s hand has a card for the part `l` of a cast and others for `own`, the part that its face
/// or the cost chosen for it asks for: one card pays for one of them (CR 118.3, 601.2h).
fn both_paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    own: Option<Leg>,
    l: &Leg,
) -> Result<bool, StepError> {
    let o = here(cx, slot);
    let fits = costs::fitting(cx, (o, seat), l)?;
    if fits.iter().all(|w| *w == 0) {
        return Ok(false);
    }
    let Some(mut own) = own.filter(costs::from_hand) else {
        return Ok(true);
    };
    // The cards no one picks are counted as those of a choice.
    if own.kind == leg::DISCARD_RANDOM {
        own.kind = leg::DISCARD;
    }
    let its = costs::fitting(cx, (o, seat), &own)?;
    let mut all = Apart::NONE;
    let both = all.add(fits, l.picks()) && all.add(its, own.picks()) && all.met();
    // Engine point (CR 118.3): wrong, one card pays for both parts.
    Ok(both || gx_state::mutant::on("one-card-pays-two-discards"))
}

/// Whether the cast in frame `f` can pay `own`, a part it may choose, beside the card that retrace or
/// jump-start asks for (CR 118.3, 601.2b, 601.2h).
pub(in crate::control::cast) fn room<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    own: &Leg,
) -> Result<bool, StepError> {
    match costs::way_leg(cx, f, o).filter(|l| costs::from_hand(own) && costs::from_hand(l)) {
        Some(l) => both_paid(cx, (seat, o.slot), Some(*own), &l),
        None => Ok(true),
    }
}
