//! `gx-core::control::land`: playing a land, a special action (CR 116.2a,
//! 305.1 to 305.3).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (the `SPECIAL` class, the priority handler's `SpecialAction` arm);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! - **Listing.** At a `Priority` decision the holder may play a land when
//!   it is the active seat, the stack is empty, the step is a main phase
//!   (305.1, 116.2a) and its lands played this turn (the seat record's
//!   `lands_played`, 01) are below [`limit`] (305.2). Only the holder's
//!   hand is walked, once, in ascending slot order, with the seat's cards on
//!   an adventure in exile (CR 716.3d: the card may be played from there; a
//!   seat with none costs one byte read); each land card gives
//!   `code(SPECIAL, operand(slot, face))`: the slot in bits 8 to 18 and the
//!   face it is played with in bits 0 to 7 ([`action::PLAY_LAND`], 0), so
//!   the codes ascend by slot (04 "Data": canonical legal order). A card in hand
//!   is read by its printed face (no effect changes a hand card's types
//!   yet). A modal double-faced card whose back face is a land also lists
//!   [`action::PLAY_BACK`] (CR 712.9): it enters with that face up, through
//!   the `ZoneMove`'s `b` (`gx_state` `enter_face`).
//! - **Action.** The land moves to the battlefield by a `ZoneMove` with
//!   cause `Play` through `act` (D4: enters-the-battlefield replacements and
//!   triggers see it; it never uses the stack, 305.1, 116.3). The fold counts
//!   it in `lands_played`. The player keeps priority with the pass count at
//!   zero, and CR 117.5's loop runs again before the next decision.

use gx_prog::player_rule::{gate, kind};
use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Seat;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Buffer;

use super::cast::faces::on_adventure;
use super::cast::origin::{exile_permit, exile_rule, permit, top_permit};
use super::{Ctx, FrameRef, GameStore, StepError, player_rules, priority, step};
use crate::legal::{Sink, class, code};

/// The `SPECIAL` operand of playing the land in `slot` with face `face`
/// up: `slot << 8 | face`.
pub const fn operand(slot: u16, face: u8) -> u32 {
    (slot as u32) << 8 | face as u32
}

/// A `SPECIAL` operand's slot and face ([`operand`]'s inverse).
pub const fn split(arg: u32) -> (u16, u8) {
    ((arg >> 8) as u16, arg as u8)
}

/// Special actions: the action byte of a `SPECIAL` operand (bits 0 to 7;
/// CR 116.2).
pub mod action {
    /// Play a land (CR 116.2a, 305.1).
    pub const PLAY_LAND: u32 = 0;
    /// Play a modal double-faced card with its back face up, when that
    /// face is a land (CR 712.9, 712.8b).
    pub const PLAY_BACK: u32 = 1;
    /// Turn a face-down creature card face up by paying its mana cost
    /// (CR 116.2b, 701.40b, 701.58b, 708.7).
    pub const TURN_FACE_UP: u32 = 2;
    /// Turn a cloaked card with morph or disguise face up by paying its mana
    /// cost, the cloak's way, rather than its morph or disguise cost (CR
    /// 701.58c, 701.58d).
    pub const TURN_FACE_UP_BY_MANA: u32 = 3;
    /// Exile a card with suspend from hand with its time counters
    /// (CR 116.2f, 702.62a; `control::special::suspend`).
    pub const SUSPEND: u32 = 4;
    /// Pay {2} and exile a card with foretell from hand face down
    /// (CR 116.2h, 702.143a; `control::special::foretell`).
    pub const FORETELL: u32 = 5;
    /// Pay the plot cost and exile a card with plot from hand face up
    /// (CR 116.2k, 702.170a; `control::special::plot`).
    pub const PLOT: u32 = 6;
    /// Pay the mana cost of a Room's locked left half to unlock it
    /// (CR 116.2m, 709.5e; `control::special::room`); the right half is
    /// [`UNLOCK_RIGHT`].
    pub const UNLOCK_LEFT: u32 = 7;
    /// Pay the mana cost of a Room's locked right half to unlock it.
    pub const UNLOCK_RIGHT: u32 = 8;
    /// Pay for the end of an effect that lasts until its controller does
    /// (CR 116.2c, 611.2a; `control::special::end_effect`).
    pub const END_EFFECT: u32 = 9;
    /// Pay the mana cost of the top card of the library, which a rule gives it as its plot cost, and exile it
    /// face up (CR 116.2k, 702.170a; `control::special::plot`); its own plot cost is [`PLOT`].
    pub const GIVEN_PLOT: u32 = 10;
}

/// The land card type bit (02-signature order).
pub(crate) const LAND: u16 = 1 << 8;

/// Lands a seat may play this turn (CR 305.2): one, plus one more for each
/// active "you may play an additional land on each of your turns" permanent
/// that seat controls (CR 305.2, `Program::player_rules`), and none while a rule says that
/// the seat can't play lands (CR 101.2). The one place the limit is read. A program with no player rule pays one flag test here and
/// never walks the battlefield.
pub fn limit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<u8, StepError> {
    Ok(left_open(cx, seat)?.0)
}

/// [`limit`], and whether a rule bars `seat`'s lands from the hand alone (CR 101.2, 305.1): one walk finds both.
fn left_open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(u8, bool), StepError> {
    if !cx.env.derive.prog.has_player_rules() {
        // A rule an effect gave for the turn needs no card with a player rule;
        // a program with no such effect reads no row.
        let n = if cx.env.derive.prog.has_turn_rules() {
            turn_limit(cx.g, seat)
        } else {
            1
        };
        return Ok((n, false));
    }
    cx.pull(gx_view::derive::ViewId::Chars)?;
    Ok(rules_of(cx.env.derive.prog, cx.g, &cx.d.view(), seat))
}

/// The plain part of a `CANT_PLAY_LANDS` rule's `n`: 0 bars every zone, [`cant_play_lands::FROM_HAND`](gx_prog::player_rule::cant_play_lands) bars only the hand.
#[inline]
fn plain(n: u8) -> u8 {
    // Engine point (CR 305.2, 611.3a): wrong, the condition bits are read as the number.
    if gx_state::mutant::on("land-ban-reads-raw-number") {
        n
    } else {
        gate::plain(n)
    }
}

/// [`left_open`] from an already pulled `chars` view.
/// Only a program with a player rule reaches this walk (CR 305.2).
#[cold]
#[inline(never)]
fn rules_of<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn gx_view::derive::Program,
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    seat: u8,
) -> (u8, bool) {
    let mut n = if prog.has_turn_rules() {
        u16::from(turn_limit(g, seat))
    } else {
        1
    };
    // CR 101.2: "can't play lands" wins over every permission to, so no play is left, however many the
    // seat has made.
    let (mut banned, mut hand) = (false, false);
    let want = |k| matches!(k, kind::EXTRA_LANDS | kind::CANT_PLAY_LANDS);
    player_rules::each_where(prog, g, v, seat, want, |r| match r.what() {
        kind::EXTRA_LANDS => n = n.saturating_add(u16::from(plain(r.n))),
        _ => match plain(r.n) {
            0 => banned = true,
            gx_prog::player_rule::cant_play_lands::FROM_HAND => hand = true,
            _ => {}
        },
    });
    // Engine point (CR 101.2): wrong, a ban on lands from the hand is not read.
    let hand = hand && !gx_state::mutant::on("play-from-hand-ban-allows-lands");
    // Engine point (CR 305.2): wrong, the ban is not read.
    if banned && !gx_state::mutant::on("land-play-ban-unread") {
        return (0, hand);
    }
    (n.min(u16::from(u8::MAX)) as u8, hand)
}

/// One land play, plus the plays the effects that resolved this turn gave
/// `seat` (CR 305.2, 611.2a; `marks::link::TURN_RULE`).
#[cold]
#[inline(never)]
fn turn_limit<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> u8 {
    let more = crate::marks::turn_rule::sum(g, seat, gx_prog::player_rule::kind::EXTRA_LANDS);
    (1 + more).min(u16::from(u8::MAX)) as u8
}

/// `seat`'s lands played this turn (the seat record's `lands_played`).
pub fn played<G: EmitStore>(g: &mut G, seat: u8) -> u8 {
    g.regions()
        .seats
        .get(usize::from(seat))
        .map_or(0, |s: &Seat| s.lands_played)
}

/// Whether an effect that lets `seat` play a card as it resolves may play a land:
/// on that seat's own turn, with a land play left (CR 305.2, 305.3). Neither the
/// step nor the stack is asked, since the effect gives the time (608.2g).
#[cold]
#[inline(never)]
pub(super) fn play_left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    use gx_state::store::d13_multiplayer::SeatHeader;
    let active =
        cx.g.regions()
            .header
            .seat_fields
            .get(core::mem::offset_of!(SeatHeader, active))
            .copied();
    Ok(active == Some(seat) && played(cx.g, seat) < limit(cx, seat)?)
}

/// Which land plays are open to a seat, cards aside (CR 305.1, 305.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Open {
    /// None.
    Shut,
    /// Any but one from the hand, which a rule bars (CR 101.2).
    BeyondHand,
    /// Any.
    All,
}

/// Whether `seat` may play a land now assuming the stack is empty (CR 305.1
/// to 305.3, 116.2a): active seat, main phase, a land play left; and from where.
pub(super) fn may_play_empty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Open, StepError> {
    use core::mem::offset_of;
    use gx_state::store::d13_multiplayer::SeatHeader;
    let (active, cursor) = {
        let r = cx.g.regions();
        (
            r.header
                .seat_fields
                .get(offset_of!(SeatHeader, active))
                .copied(),
            r.turn_plan.cursor,
        )
    };
    // Engine point (CR 116.2a): a land is played in any step of the turn.
    let main = cursor == step::id::MAIN1
        || cursor == step::id::MAIN2
        || gx_state::mutant::on("land-play-in-any-step");
    // Engine point (CR 505.6b): a seat that is not the active seat may play a land.
    let other_seat = active != Some(seat) && !gx_state::mutant::on("land-play-any-seat");
    if other_seat || !main {
        return Ok(Open::Shut);
    }
    let played = played(cx.g, seat);
    // CR 305.2: the base land-play limit is at least 1 unless a rule says that the seat can't play
    // lands, so in a program without one, zero lands played leaves a play open without a walk of the battlefield.
    if played == 0 && !player_rules::may_ban_lands(cx.env.derive.prog) {
        return Ok(Open::All);
    }
    let (limit, hand_barred) = left_open(cx, seat)?;
    // Engine point `land-play-allows-equal` (CR 305.2a): wrong, a land play is
    // legal while the lands played do not exceed the limit.
    let open = played < limit
        || (played == limit && gx_state::mutant::on("land-play-allows-equal"))
        || (gx_state::mutant::on("land-permission-ignores-limit") && permission_land(cx, seat));
    Ok(match (open, hand_barred) {
        (false, _) => Open::Shut,
        (true, true) => Open::BeyondHand,
        (true, false) => Open::All,
    })
}

/// Engine point `land-permission-ignores-limit` (CR 305.2b), cold: whether a
/// static play permission offers `seat` a land now.
#[cold]
#[inline(never)]
fn permission_land<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    let mut walk = super::cast::SlotWalk::empty();
    top_permit::lands(cx, seat, &mut walk).is_ok() && walk.pop().is_some()
}

/// Whether `seat` may play a land now, cards aside (CR 305.1 to 305.3,
/// 116.2a): the active seat, a main phase, an empty stack, a land left.
fn may_play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Open, StepError> {
    let empty = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
    };
    if !empty {
        return Ok(Open::Shut);
    }
    may_play_empty(cx, seat)
}

/// Which faces of `card` may be played as a land (CR 712.12): bit 0 its main face, bit
/// 1 the back face of a modal double-faced card (CR 712.9; a transforming
/// card is played front face up, 712.8). The layout is read only when the
/// program has multi-faced cards (`Features::faces`, read once per
/// listing), once per hand card while a land play is open ([`may_play`]).
pub(super) fn land_faces(prog: &dyn gx_view::derive::Program, faced: bool, card: u16) -> u8 {
    use gx_view::ce::part::layout;
    let main = u8::from(prog.face(card, 0).types & LAND != 0);
    let back = faced && prog.layout(card) == layout::MODAL && prog.face(card, 1).types & LAND != 0;
    main | u8::from(back) << 1
}

/// Whether the card in `slot` is in `seat`'s hand, or on an adventure in
/// exile for `seat` (CR 716.3d), and may be played with face `face` up
/// (`action` of [`action`]). A card on an adventure is played with its main
/// face only (CR 712.9 is for a hand card).
fn land_playable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    face: u32,
) -> bool {
    // CR 305.1, 712.12: a land exiled for the seat to play, while its window is open, with any of
    // its faces that is one.
    let permitted =
        (face == action::PLAY_LAND || !back_kept()) && exile_permit::land_permitted(cx, seat, slot);
    let prog = cx.env.derive.prog;
    let n = cx.g.regions().n;
    let discarded = discarded_at(cx.g, slot);
    cx.g.regions()
        .slots
        .get(usize::from(slot))
        .filter(|s| {
            permitted
                || (face == action::PLAY_LAND && mayhem(prog, s, seat, discarded))
                || s.zone == zone::hand(usize::from(seat))
                || (face == action::PLAY_LAND && on_adventure(s, seat, n))
        })
        .is_some_and(|s| {
            face < 2 && land_faces(prog, prog.features().faces, s.card) & (1 << face) != 0
        })
}

/// Whether the card now in `slot` arrived where it is by being discarded this turn.
pub(super) fn discarded_at<G: GameStore>(g: &mut G, slot: u16) -> bool {
    let incarnation = (g.regions().slots.get(usize::from(slot))).map_or(0, |s| s.incarnation);
    crate::marks::discarded(g, ObjRef { slot, incarnation }.to_u32())
}

/// Whether the card in `s` has mayhem without a cost and lies in `seat`'s graveyard, `discarded` there this turn:
/// then they may play it (CR 702.187c).
pub(super) fn mayhem(
    prog: &dyn gx_view::derive::Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
    seat: u8,
    discarded: bool,
) -> bool {
    // Engine point (CR 702.187c): wrong, a card that was milled may be played too.
    let was = discarded || gx_state::mutant::on("mayhem-land-of-any-card");
    was && s.zone == zone::graveyard(usize::from(seat))
        && prog.casting(s.card, 0).iter().any(|c| c.mayhem())
}

/// The bit of a land play's action byte that says which use of a permission it takes, when it can be
/// played with several that differ: `USE | k << 1 | face`, `k` from 1. The first is the plain play.
const USE: u8 = 0x40;

/// The action byte of the land play with `face` up that takes use `k` of the permissions that cover it.
pub const fn with_use(face: u8, k: u8) -> u8 {
    USE | k << 1 | face
}

/// The face and the use that the action byte `b` of a land play names.
pub const fn face_and_use(b: u8) -> (u8, usize) {
    if b & USE != 0 {
        (b & 1, ((b & !USE) >> 1) as usize)
    } else {
        (b, 0)
    }
}

/// Engine point (CR 712.12): wrong, a card a permission names is a land by its main face alone.
pub(super) fn back_kept() -> bool {
    gx_state::mutant::on("permitted-land-front-face-only")
}

/// Pushes `slot`'s play-land codes into `sink`; returns false when `sink` stops.
pub(super) fn push_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, faced): (u8, bool),
    slot: u16,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (faces, hand) = (cx.g.regions().slots.get(usize::from(slot))).map_or((0, true), |x| {
        let hand = x.zone == zone::hand(usize::from(x.owner()));
        (land_faces(prog, faced, x.card), hand)
    });
    let mut more = [0; 2];
    for a in [action::PLAY_LAND, action::PLAY_BACK] {
        // CR 712.12: outside the hand, a card with a land on its back is asked for each face.
        let open = faces & (1 << a) != 0
            && (hand
                || faces & 2 == 0
                || land_playable(cx, seat, slot, a)
                || top_permit::land_ok(cx, seat, (slot, a as u8))?);
        if open
            && !kept_out(cx, seat, (slot, a as u8))?
            && !sink.push(code(class::SPECIAL, operand(slot, a as u8)))
        {
            return Ok(false);
        }
        if open
            && !hand
            && let Some(n) = more.get_mut(a as usize)
        {
            *n = more_uses(cx, seat, (slot, a as u8))?;
        }
    }
    if more == [0; 2] {
        return Ok(true);
    }
    // CR 601.3: the same play with each other use of a permission, for its player to choose from.
    for act in USE..=USE | 0x3F {
        let (face, k) = face_and_use(act);
        if k != 0
            && more.get(usize::from(face)).is_some_and(|&n| k <= n)
            && !sink.push(code(class::SPECIAL, operand(slot, act)))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// How many uses past the first the land play of the graveyard card in `slot`, its face `face` up, can take.
fn more_uses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Result<usize, StepError> {
    let n = top_permit::uses(cx, seat, at)?.len();
    if n < 2 || land_playable(cx, seat, at.0, at.1.into()) || kept_out(cx, seat, at)? {
        return Ok(0);
    }
    Ok(n - 1)
}

/// Whether an effect says that the card in `slot`, played by `seat` with face `face` up, can't enter
/// the battlefield (CR 614.17): the same row [`play`] would propose, held against what can't happen. "Can't"
/// wins over what lets a player play the card (CR 101.2), so the play isn't offered; it would leave the
/// game as it was, to be offered again. One flag test for a program with no such effect.
fn kept_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Result<bool, StepError> {
    // Engine point (CR 101.2): wrong, the play is offered.
    if !cx.env.derive.prog.has_cant_enter() || gx_state::mutant::on("land-that-cant-enter-offered")
    {
        return Ok(false);
    }
    let ev = entering(cx, seat, (slot, face))?;
    super::activate::forbidden(cx, &ev)
}

/// The move to the battlefield that is `seat`'s play of the land in `slot` with face `face` up (CR 305.1, 712.9: it
/// enters with the face it was played as, `b`, 0 the main face).
fn entering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Result<Event, StepError> {
    let slots = cx.g.regions().slots;
    let incarnation = (slots.get(usize::from(slot)))
        .map(|s| s.incarnation)
        .ok_or(StepError::OutOfRange)?;
    let o = ObjRef { slot, incarnation };
    let to = pack_dest(zone::battlefield(cx.layout_seats()), Pos::Bottom);
    Ok(Event::zone_move(0, o.to_u32(), to, Cause::Play)
        .with_seat(seat)
        .with_b(u32::from(face)))
}

/// Adds to `walk`, which holds the hand, the other slots whose land plays
/// `seat` is offered while a land play is open: the cards on an adventure in
/// exile (CR 716.3d), the lands exiled for the seat to play (CR 305.1) and the
/// lands the static play permissions offer (CR 305.1, 601.3). The one place
/// these sources are joined, for every listing that holds land plays. Inlined,
/// and the walk passed by reference: this is on the path of every listing.
#[inline(always)]
pub(super) fn beyond_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut super::cast::SlotWalk,
) -> Result<(), StepError> {
    super::cast::faces::adventures(cx.g, seat, walk);
    exile_permit::lands(cx, seat, walk);
    if !cx.env.derive.prog.has_play_permits() {
        return Ok(());
    }
    exile_rule::slots(cx, seat, true, walk);
    top_permit::lands(cx, seat, walk)
}

/// Appends `seat`'s play-land actions assuming the stack is already known
/// empty (`priority::enumerate` checked it once for both lands and split
/// second). The rule read can fail to pull the views, so the error reaches
/// the listing's caller rather than silently dropping the land plays.
pub(super) fn list_empty_stack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let mut walk = match may_play_empty(cx, seat)? {
        Open::Shut => return Ok(()),
        Open::BeyondHand => super::cast::SlotWalk::empty(),
        Open::All => super::cast::SlotWalk::hand(cx.g, seat),
    };
    let faced = cx.env.derive.prog.features().faces;
    beyond_hand(cx, seat, &mut walk)?;
    while let Some(slot) = walk.pop() {
        if !push_slot(cx, (seat, faced), slot, sink)? {
            return Ok(());
        }
    }
    Ok(())
}

/// Appends `seat`'s play-land actions, `code(SPECIAL, operand(slot,
/// face))` ascending (for one card, main face first), to a priority
/// decision's list: one walk over the hand in slot order, each card read
/// once (B-F52).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let empty = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
    };
    if empty {
        list_empty_stack(cx, seat, sink)?;
    }
    Ok(())
}

/// Plays the land in `slot` for `seat` (CR 305.1): checks the action is
/// still legal, then the `ZoneMove` (cause `Play`) through `act`. The seat
/// keeps priority with the pass count reset (116.3).
pub fn play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    arg: u32,
) -> Result<(), StepError> {
    let (slot, act) = split(arg);
    let (face, with) = face_and_use(act);
    let at = (slot, face);
    let face = u32::from(face);
    let permitted =
        face < 2 && !land_playable(cx, seat, slot, face) && top_permit::land_ok(cx, seat, at)?;
    let open = may_play(cx, seat)?;
    let hand = zone::hand(usize::from(seat));
    let slots = cx.g.regions().slots;
    let in_hand = slots.get(usize::from(slot)).is_some_and(|s| s.zone == hand);
    if open == Open::Shut
        || open == Open::BeyondHand && in_hand
        || !(permitted || land_playable(cx, seat, slot, face))
        || kept_out(cx, seat, at)?
        || with != 0 && !permitted
    {
        return Err(StepError::OutOfRange);
    }
    let mut ev = entering(cx, seat, at)?;
    if permitted && !top_permit::spend_land(cx, seat, at, with)? {
        return Err(StepError::OutOfRange);
    }
    let exile = zone::exile(cx.g.regions().n);
    if cx
        .g
        .regions()
        .slots
        .get(usize::from(slot))
        .is_some_and(|s| s.zone == exile)
    {
        let by = permit::used(cx, seat, at, None);
        // CR 614.1d: a permission may say that its land enters tapped.
        if by.tapped {
            ev = ev.with_b(ev.b | enter_face::TAPPED);
        }
        // CR 601.3, 305.1: a permission to play one card is used up by the land.
        permit::use_up(cx, by.one)?;
    }
    priority::after_action(cx, f)?;
    // Engine point (CR 405.6d): the land play is put on the stack.
    if gx_state::mutant::on("land-play-uses-stack") {
        let to = pack_dest(zone::stack(cx.layout_seats()), Pos::Top);
        ev = Event::zone_move(0, ev.a, to, Cause::Play)
            .with_seat(seat)
            .with_b(ev.b);
    }
    // Engine point (CR 712.9): wrong, a land played as its back face enters front face up.
    if gx_state::mutant::on("modal-land-enters-front") {
        ev = ev.with_b(0);
    }
    // A replacement choice pushes its `Replace` frame above this one; the
    // `Priority` frame poses again once it pops.
    step::propose_one(cx, f.at, ev)?;
    Ok(())
}
