//! `gx-core::control::cast::faces`: choosing a face as a spell is cast (CR
//! 601.2a; 11 "Choosing a face"): either face of a modal double-faced card
//! (712.8b), one half of a split card (709.3), an Adventurer card as its
//! creature or as its Adventure (716.3), an Adventurer card on an
//! adventure in exile as its creature only (716.3d), and a card with bestow
//! as itself or bestowed (702.103a).
//!
//! A cast action's operand is the slot (bits 8 to 18), the cast-as mode
//! (4 to 7) and the face (0 to 3) ([`arg`]): a card's codes sort by its
//! slot first, so every face of one card lists before the next slot's
//! (04 "Data": canonical legal order; B-F17). A normal card
//! lists one action with face and mode 0.
//!
//! Cost: one `Program::layout` read per card the listing already visits;
//! a normal card lists as before, plus one `Program::has_face_down_cast`
//! read (CR 708.4: a face-down cast for {3}, [`super::facedown`]) when its
//! printed cast is listed or not; a card without the fact reads nothing else. Exile is read only when the seat's
//! `adventures` count, kept by the `ZoneMove` fold, is not 0.
//!
//! Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md).

use gx_prog::spell::Spell;
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::ce::part::{layout, split};

use super::super::{Ctx, GameStore};
use super::castable_card as listed;
use super::{Listing, SlotWalk};
use crate::legal::{Sink, class, code};

/// A cast operand's slot, face and cast-as mode: the inverse of `arg`
/// (`cast::operand`).
pub const fn split(arg: u32) -> (u16, u8, u8) {
    (
        (arg >> 8) as u16,
        (arg & 0xf) as u8,
        ((arg >> 4) & 0xf) as u8,
    )
}

/// The cast operand of `slot` cast as `face` in mode `mode`: `slot << 8 |
/// mode << 4 | face`, 19 of the 24 operand bits at the largest layout.
pub const fn arg(slot: u16, face: u8, mode: u8) -> u32 {
    (slot as u32) << 8 | ((mode & 0xf) as u32) << 4 | (face & 0xf) as u32
}

/// The spell of face `face` of the card in `slot`.
pub(super) fn spell_at<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
    face: u8,
) -> Option<Spell<'p>> {
    let card = g.regions().slots.get(usize::from(slot))?.card;
    super::facedown::spell_of(prog, card, face)
}

/// Whether `s` is a card on an adventure in exile that `seat` may cast: the
/// Adventure's controller as it resolved, which the `Resolve` move into
/// exile keeps as the slot's controller (CR 716.3d; 11 "Built decisions").
pub(in crate::control) fn on_adventure(s: &Slot, seat: u8, n: usize) -> bool {
    s.zone == zone::exile(n) && s.cast_as == cast_as::ON_ADVENTURE && s.controller() == seat
}

/// The faces and modes a card of `lay` may be cast as from where the
/// listing finds it (an Adventurer on an adventure offers face 0 only): at
/// most three, `None` past the end. `flags` are the card's
/// `Program::split_flags` (read for a split card only, else 0) and
/// `in_yard` is whether the card lies in a graveyard. A split card with an
/// aftermath half (CR 702.127a) offers only its first half, but from a
/// graveyard, where something else permits the cast, both (709.3): that half as
/// [`origin::AFTERMATH`](super::origin::AFTERMATH). What the card itself permits
/// there is [`origin::aftermath`](super::origin::aftermath). A split card with fuse also offers the
/// fused cast (face 0, [`cast_as::FUSED`]) after its halves, never from a
/// graveyard (CR 702.102a); [`list_card`] offers it from a hand only.
pub(crate) fn options(lay: u8, flags: u8, in_yard: bool) -> [Option<(u8, u8)>; 3] {
    match lay {
        layout::MODAL => [Some((0, cast_as::NORMAL)), Some((1, cast_as::NORMAL)), None],
        // Engine point (CR 709.3, 702.127a): wrong, from a graveyard no effect lets the first half
        // be cast.
        layout::SPLIT if flags & split::AFTERMATH != 0 => [
            (!(in_yard && gx_state::mutant::on("aftermath-hides-the-first-half")))
                .then_some((1, cast_as::HALF)),
            in_yard.then_some((2, super::origin::AFTERMATH)),
            None,
        ],
        layout::SPLIT => [
            Some((1, cast_as::HALF)),
            // Engine point (`gx-scenario` `mutant::eng_split_one_card`).
            (!gx_state::mutant::on("split-lists-one-half")).then_some((2, cast_as::HALF)),
            (flags & split::FUSE != 0 && !in_yard).then_some((0, cast_as::FUSED)),
        ],
        // Engine points (CR 721.1, 721.3): an Omen card lists no inset, or lists
        // only the inset and never the card.
        layout::OMEN if gx_state::mutant::on("omen-inset-not-offered") => {
            [Some((0, cast_as::NORMAL)), None, None]
        }
        layout::OMEN if gx_state::mutant::on("omen-card-only-as-inset") => {
            [Some((1, cast_as::INSET)), None, None]
        }
        // CR 716.3 and 721.3: the card, or its inset (an Adventure or an Omen).
        layout::ADVENTURE | layout::OMEN => {
            [Some((0, cast_as::NORMAL)), Some((1, cast_as::INSET)), None]
        }
        // Engine point (CR 721.2a): a card with no Omen lists an inset to cast.
        layout::TRANSFORMING if gx_state::mutant::on("inset-offered-without-omen") => {
            [Some((0, cast_as::NORMAL)), Some((1, cast_as::INSET)), None]
        }
        // CR 723.3, 723.4: the prepare spell is never cast from the card itself.
        layout::PREPARE if gx_state::mutant::on("prepare-spell-cast-from-hand") => {
            [Some((0, cast_as::NORMAL)), Some((1, cast_as::NORMAL)), None]
        }
        // Engine point (CR 702.160a): a prototype card may be cast prototyped
        // only; the choice of the normal face is lost.
        layout::PROTOTYPE if gx_state::mutant::on("prototype-card-only-prototyped") => {
            [Some((1, cast_as::PROTOTYPE)), None, None]
        }
        layout::PROTOTYPE => [
            Some((0, cast_as::NORMAL)),
            Some((1, cast_as::PROTOTYPE)),
            None,
        ],
        // CR 702.103a: the card, or bestowed (face 1, the bestowed Aura, whose
        // cost is the bestow cost). CR 702.140a: or for its mutate cost.
        layout::BESTOW | layout::MUTATE => {
            [Some((0, cast_as::NORMAL)), Some((1, cast_as::NORMAL)), None]
        }
        layout::ROOM => room_options(),
        _ => [Some((0, cast_as::NORMAL)), None, None],
    }
}

/// A Room is cast as either half, never fused (CR 709.5d). Out of line, so a
/// game with no Room pays nothing for it.
#[cold]
#[inline(never)]
fn room_options() -> [Option<(u8, u8)>; 3] {
    [Some((1, cast_as::HALF)), Some((2, cast_as::HALF)), None]
}

/// The card in `slot`: its id, whether `seat` may cast it from where it is
/// (its hand, or an adventure in exile, CR 716.3d), and whether it is on
/// an adventure; one slot read.
pub(super) fn read_card<G: EmitStore>(g: &mut G, seat: u8, slot: u16) -> (u16, bool, bool) {
    let r = g.regions();
    r.slots
        .get(usize::from(slot))
        .map_or((0, false, false), |s| {
            let away = on_adventure(s, seat, r.n);
            (
                s.card,
                s.zone == zone::hand(usize::from(seat)) || away,
                away,
            )
        })
}

/// [`list_card`] for the listing's copies without casting records, which the
/// compiler inlines or not as it sees fit: forced in, it costs them more.
pub(super) fn list_card_lean<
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
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    list_card::<_, _, _, _, MODS, FLEX, false>(cx, seat, slot, sink, memo)
}

/// Appends the cast actions of the card in `slot`, one per castable face;
/// false when the sink is full. The slot is read once; a normal card in a
/// hand lists one action exactly as before faces existed.
#[inline(always)]
pub(super) fn list_card<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let (card, ok, away) = read_card(cx.g, seat, slot);
    let lay = cx.env.derive.prog.layout(card);
    if lay == layout::NORMAL || away {
        let printed =
            !listed::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, (card, ok), 0, memo)
                .unwrap_or(false)
                || sink.push(code(class::CAST, arg(slot, 0, 0)));
        // Engine point (CR 702.37d): a card without a morph ability is offered
        // a face-down cast too.
        let morph = cx.env.derive.prog.has_face_down_cast(card)
            || gx_state::mutant::on("face-down-cast-without-morph");
        // Engine point (CR 702.168a, 702.168c): a card with disguise is not
        // offered the face-down cast it allows.
        let morph = morph
            && !(cx.env.derive.prog.face_down_profile(card)
                == gx_view::ce::part::face_down::DISGUISE
                && gx_state::mutant::on("disguise-face-down-unoffered"));
        if !printed || away || !morph {
            return printed;
        }
        // CR 708.4: after the printed cast, the face-down cast for {3}.
        return !super::facedown::castable(cx, seat, (slot, card), memo)
            || sink.push(code(class::CAST, arg(slot, 0, cast_as::FACE_DOWN)));
    }
    let flags = if lay == layout::SPLIT {
        cx.env.derive.prog.split_flags(card)
    } else {
        0
    };
    for (face, mode) in options(lay, flags, false).into_iter().flatten() {
        // CR 702.102a: fused only "from their hand".
        if mode == cast_as::FUSED && !ok {
            continue;
        }
        if listed::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, (card, ok), face, memo)
            .unwrap_or(false)
            && !sink.push(code(class::CAST, arg(slot, face, mode)))
        {
            return false;
        }
    }
    // CR 702.162a: More Than Meets the Eye — cast a transforming card converted (back face up)
    // for its alternative cost from hand or command zone.
    if CASTING
        && lay == layout::TRANSFORMING
        && super::origin::disturb::converted_castable(cx, seat, (slot, card), ok, memo)
            .unwrap_or(false)
        && !sink.push(code(class::CAST, arg(slot, 1, cast_as::TRANSFORMED)))
    {
        return false;
    }
    true
}

/// Adds `seat`'s cards on an adventure in exile (CR 716.3d) to the
/// listing's walk, when its count says it has any: one pass over exile.
pub(in crate::control) fn adventures<G: EmitStore>(g: &mut G, seat: u8, walk: &mut SlotWalk) {
    let r = g.regions();
    if !r
        .seats
        .get(usize::from(seat))
        .is_some_and(|s| s.adventures > 0)
    {
        return;
    }
    for &s in zone::segment(r.order, r.zones, r.index, zone::exile(r.n)) {
        if r.slots
            .get(usize::from(s))
            .is_some_and(|x| on_adventure(x, seat, r.n))
        {
            walk.insert(s);
        }
    }
}
