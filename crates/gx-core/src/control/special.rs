//! `gx-core::control::special`: special actions other than playing a land,
//! starting with turning a face-down creature card face up by paying its
//! printed mana cost (CR 116.2b, 701.40b, 701.58b, 708.7, 708.8).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md)
//! (the `SPECIAL` class, the priority handler's `SpecialAction` arm);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! - **Hot path.** [`any_face_down`] pulls `sba_cand` (already fresh at
//!   priority) and tests one 64-bit word mask from `gx_view::act_sets::face_down`.
//!   When no permanent on the battlefield is face down, listing costs nothing
//!   further and `land::list_empty_stack` runs directly.
//! - **Canonical order.** Both playing a land and turning a permanent face up
//!   live in `class::SPECIAL`, with the slot in the operand's high bits.
//!   [`list_with_lands`] merges the hand's land slots and the battlefield's
//!   face-down slots in strictly ascending slot order.
//! - **Payment.** [`turn_face_up`] reuses the cost-only `Activate` frame
//!   (`flag::NO_STACK | flag::MARKED | flag::COST_ONLY`) at stage `TOTAL`
//!   under an undo mark. Its synthetic routine runs `TURN_FACE_UP ctx.source; RET`
//!   at `COMMIT`, so payment succeeds before the permanent turns face up,
//!   replacements (CR 708.11) and triggers (CR 708.8) observe `TurnFaceUp`,
//!   an abandoned payment rolls back cleanly, and no stack object is created.

use core::mem::offset_of;

/// Engine point (CR 702.61a): split second does not bind the controller of the
/// spell on top of the stack. Debug builds only.
#[cold]
pub(super) fn spares_controller<G: gx_state::event::EmitStore>(g: &mut G, holder: u8) -> bool {
    gx_state::mutant::on("split-second-spares-controller")
        && super::priority::stack_top(g).is_some_and(|(_, c)| c == holder)
}

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing};
use gx_state::event::emit::open_mark_logged;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone::{self, status};
use gx_view::act_sets;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::activate::{self, flag, stage};
use super::cast::SlotWalk;
use super::land;
use super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, code};
use crate::mana::{self, Supply};

pub mod end_effect;
pub mod foretell;
pub mod plot;
pub mod room;
pub mod suspend;

/// Synthetic cost-ability key stored in `CastFrame::ability` for a
/// turn-face-up special action (`control::activate::cost_only`), from the
/// engine mark registry.
pub(super) use crate::marks::routine::{COST_KEY, COST_KEY_MANA};

/// Built-in 2-op routine for turning a face-down permanent face up (CR 708.7):
/// `TURN_FACE_UP ctx.source; RET`.
const TURN_UP_OPS: [Op; 2] = [
    Op::new(
        Opcode::TurnFaceUp,
        Mode::Ctx as u8,
        OpCtx::Source as u16,
        0,
        0,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// Built-in 5-op routine for turning a face-down permanent with megamorph face
/// up by paying its megamorph cost (CR 702.37b, 708.7): one batch turns
/// `ctx.source` face up and puts a +1/+1 counter on it simultaneously, so
/// replacements and `TurnFaceUp` triggers observe both together.
const TURN_UP_MEGAMORPH_OPS: [Op; 5] = [
    Op::new(Opcode::BatchOpen, 0, 0, 0, 0),
    Op::new(
        Opcode::TurnFaceUp,
        Mode::Ctx as u8,
        OpCtx::Source as u16,
        0,
        0,
    ),
    Op::new(
        Opcode::AddCounters,
        (Mode::Ctx as u8) | (Mode::Imm as u8) << 2 | (Mode::Imm as u8) << 4,
        OpCtx::Source as u16,
        gx_view::sba_cand::counter::PLUS_ONE as u16,
        1,
    ),
    Op::new(Opcode::BatchClose, 0, 0, 0, 0),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// Synthetic cost-only `Ability` paying `cost` and turning `ctx.source` face up
/// (with a +1/+1 counter when `megamorph` is true, CR 702.37b); `legs` are the
/// cost's hybrid and Phyrexian symbols, announced as any ability's (CR 107.4e,
/// 602.2b).
fn ability_for<'p>(cost: Pips, routine: u16, legs: &'p [Leg], megamorph: bool) -> Ability<'p> {
    Ability {
        any_player: false,
        cost,
        tap: false,
        mana: false,
        effect: Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            ops: if megamorph {
                &TURN_UP_MEGAMORPH_OPS
            } else {
                &TURN_UP_OPS
            },
            consts: &[],
            regs: 0,
            timing: Timing::Instant,
            routine,
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        },
        costs: legs,
        identity: 0,
        zone: 0,
    }
}

/// Resolves the synthetic cost ability of a turn-face-up `Activate` frame `f`
/// of cost key `key`: [`COST_KEY_MANA`] pays the mana cost (CR 701.58c).
pub(super) fn cost_ability<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
    key: u16,
) -> Option<Ability<'p>> {
    let src = frame_source(cx, f);
    let si = gx_state::store::resolve(cx.g.regions().slots, src)? as usize;
    let card = cx.g.regions().slots.get(si)?.card;
    cx.pull(ViewId::Chars).ok()?;
    // CR 708.10: a copy turns up for what it copied.
    let up = turn_up_card(cx, si, card).ok()?.unwrap_or(card);
    let prog = cx.env.derive.prog;
    let (cost, legs, mega) = match morph_cost(prog, up) {
        Some(c) if key == COST_KEY => (c, morph_legs(prog, up), is_megamorph(prog, up)),
        // The frame adds the source's mana cost and symbols to such an ability (`activate::source_cost`).
        _ if !mana_legs(prog, card).is_empty() => ([0; 8], mana_legs(prog, card), false),
        _ => (
            if turns_up_free() {
                [0; 8]
            } else {
                prog.spell(card, 0)?.cost
            },
            &[][..],
            // Engine point (CR 702.37b, 701.58c): turning a cloaked megamorph
            // permanent up by its mana cost wrongly puts a +1/+1 counter on it.
            gx_state::mutant::on("megamorph-mana-way-adds-counter") && prog.is_megamorph(card),
        ),
    };
    Some(ability_for(cost, key, legs, mega))
}

/// The object a cost-only special-action frame `f` acts on.
fn frame_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> ObjRef {
    ObjRef::from_u32(cx.read(f.at as usize + offset_of!(CastFrame, obj), 4) as u32)
}

/// The morph, megamorph or disguise cost a face-down `card` turns up for
/// (CR 702.37e, 702.37b, 702.168a), if it has one.
fn morph_cost(prog: &dyn gx_view::ce::part::Program, card: u16) -> Option<Pips> {
    if gx_state::mutant::on("morph-turns-up-for-mana-cost") {
        return None;
    }
    prog.morph_cost(card)
}

/// Whether a manifested `card` with morph or disguise may be turned face up
/// for its mana cost as well (CR 701.40c, 701.40d).
fn manifest_mana_way(prog: &dyn gx_view::ce::part::Program, card: u16) -> bool {
    let disguise = prog.face_down_profile(card) == gx_view::ce::part::face_down::DISGUISE;
    // Engine points (CR 701.40c, 701.40d): a manifested card with morph (or
    // disguise) turns up by its morph (or disguise) cost only.
    if disguise {
        !gx_state::mutant::on("manifest-disguise-mana-way-unoffered")
    } else {
        !gx_state::mutant::on("manifest-morph-mana-way-unoffered")
    }
}

/// Whether `card`'s morph ability is megamorph (CR 702.37b): turning it face
/// up by paying its megamorph cost puts a +1/+1 counter on it.
fn is_megamorph(prog: &dyn gx_view::ce::part::Program, card: u16) -> bool {
    if gx_state::mutant::on("megamorph-no-counter") {
        return false;
    }
    prog.is_megamorph(card)
}

/// The hybrid and Phyrexian symbols of `card`'s morph or disguise cost, to be
/// announced as an ability's (CR 107.4e, 107.4f, 602.2b).
fn morph_legs(prog: &dyn gx_view::ce::part::Program, card: u16) -> &[Leg] {
    if gx_state::mutant::on("morph-flex-dropped") {
        return &[];
    }
    prog.morph_flex(card)
}

/// Engine point (CR 701.40b): wrong, a manifested creature card turns up for nothing.
fn turns_up_free() -> bool {
    gx_state::mutant::on("manifest-turn-up-free")
}

/// The part of the cost that stands for the mana cost of `card`, a creature card manifested or cloaked face down, when
/// that has hybrid or Phyrexian symbols, announced as an ability's (CR 107.4e, 107.4f, 701.40b, 701.58b).
fn mana_legs(prog: &dyn gx_view::ce::part::Program, card: u16) -> &'static [Leg] {
    static CARD: [Leg; 1] = [Leg {
        kind: gx_prog::spell_legs::MANA_COST_OF_SOURCE,
        n: gx_prog::spell_legs::OF_ITS_CARD,
        filter: gx_prog::filter::Filter::ANY,
    }];
    // Engine point (CR 701.40b): wrong, the symbols are free.
    if !prog.has_flex_pips()
        || prog.flex_pips(card, 0).is_empty()
        || gx_state::mutant::on("manifest-flex-dropped")
        || turns_up_free()
    {
        return &[];
    }
    &CARD
}

/// Whether any permanent on the battlefield is currently face down.
/// Reads one 64-bit word mask from `act_sets::face_down` after pulling `sba_cand`.
#[inline]
pub(super) fn any_face_down<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    cx.pull(ViewId::SbaCand).is_ok() && act_sets::face_down(&cx.d.view()).mask() != 0
}

/// The card whose turn-up ability the face-down permanent in `si`, printed
/// card `card`, would have if it were face up (CR 702.37e, 702.168d, 613.1f,
/// 708.8, 708.10): `card`, or the card it is a copy of; `None` when it would
/// have no such ability. No walk when no live `ce` entry removes abilities or
/// copies.
fn turn_up_card<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    card: u16,
) -> Result<Option<u16>, StepError> {
    // Engine point (CR 702.168d, 702.37e): skips the face-up ability check and
    // offers turning face up even while continuous effects would remove all
    // abilities from the face-up permanent.
    if gx_state::mutant::on("turn-up-ignores-lost-abilities") {
        return Ok(Some(card));
    }
    if !chars::rewrites_abilities(cx.d.view().ce_orders) {
        return Ok(Some(card));
    }
    let env = &mut *cx.env;
    let Some(up) = chars::face_up(
        &*cx.g,
        &mut *cx.d,
        &env.derive.prog,
        &mut env.derive.work,
        si,
    )
    .map_err(super::derive_error)?
    else {
        return Ok(None);
    };
    if up.flags & chars::ch_flag::LOST_ALL != 0 {
        return Ok(None);
    }
    let f = gx_view::ce::part::copy_val::face(up.copy);
    if f & gx_view::ce::part::copy_val::PROFILE != 0 {
        return Ok(None);
    }
    // Engine point (CR 708.10): a face-down copy turns up for its printed
    // card's cost, not the copied one.
    Ok(Some(
        if gx_state::mutant::on("face-down-copy-turns-up-as-printed") {
            card
        } else {
            gx_view::ce::part::copy_val::card(up.copy)
        },
    ))
}

/// Cost of turning `slot` face up for `seat`, or `None` if
/// `slot` is not a face-down non-token creature card controlled by `seat`
/// on the battlefield with a payable cost: its morph cost, else its mana cost
/// (CR 702.37e, 701.40b, 701.58b, 708.7, 118.6).
/// Assumes `Chars` is current.
///
/// With `by_mana`, the cloak's way for a cloaked card with morph or disguise
/// (CR 701.58c, 701.58d): its mana cost, `None` for any other permanent (the
/// plain turn-up already pays the mana cost there).
fn turn_up_cost<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    seat: u8,
    (slot, by_mana): (u16, bool),
) -> Result<Option<(Pips, &'p [Leg])>, StepError> {
    let si = usize::from(slot);
    let s = {
        let r = cx.g.regions();
        let Some(s) = r.slots.get(si).copied() else {
            return Ok(None);
        };
        if s.zone != zone::battlefield(r.n)
            || s.status & status::FACE_DOWN == 0
            || s.status & (status::PHASED_OUT | status::TOKEN) != 0
        {
            return Ok(None);
        }
        s
    };
    let Some(entry) = chars::get(&cx.d.view(), si) else {
        return Ok(None);
    };
    if entry.controller() != seat {
        return Ok(None);
    }
    // CR 101.2, 116.2b, 708.7: what can't be turned face up offers no action to do so.
    let up = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    let up = Event::new(EventKind::TurnFaceUp, 0).with_a(up.to_u32());
    // Engine point (CR 101.2): wrong, the action is offered and its cost paid for nothing.
    if !gx_state::mutant::on("barred-turn-up-offered")
        && super::activate::costs::forbidden(cx, &up)?
    {
        return Ok(None);
    }
    let f = gx_view::ce::part::copy_val::face(entry.copy);
    let down = |profile: u8| f == gx_view::ce::part::copy_val::PROFILE | profile;
    let cloaked = down(gx_view::ce::part::face_down::CLOAK);
    if cloaked && gx_state::mutant::on("cloaked-not-special-turn-up") {
        return Ok(None);
    }
    let prog = cx.env.derive.prog;
    let face = prog.face(s.card, 0);
    // CR 702.37e: a morph card turns up for its morph cost, even with no mana
    // cost; a manifested or cloaked creature card needs a mana cost to pay (CR 701.40b, 701.58b).
    // Engine point (CR 702.168d): a disguised permanent turns up for its mana
    // cost, not its disguise cost.
    let turn_up = |card| {
        morph_cost(prog, card).filter(|_| {
            !(down(gx_view::ce::part::face_down::DISGUISE)
                && gx_state::mutant::on("disguise-turns-up-for-mana-cost"))
        })
    };
    // `own` is the printed card's cost; `morph` that of the permanent as it
    // would be face up, another card's when it is a copy (CR 708.10).
    let own = turn_up(s.card);
    // CR 701.40c, 701.40d: a manifested card with morph or disguise turns up
    // either way too.
    let both_ways = cloaked
        || (down(gx_view::ce::part::face_down::MANIFEST) && manifest_mana_way(prog, s.card));
    let up = turn_up_card(cx, si, s.card)?;
    let morph = up.map_or(own, turn_up);
    if by_mana && (!both_ways || (own.is_none() && morph.is_none())) {
        return Ok(None);
    }
    // CR 702.37e: a morph or disguise card of another type turns up for its
    // turn-up cost; the mana-cost ways are for creature cards only.
    // Engine point (CR 702.168d): wrong, only a creature card turns up.
    if face.types & super::combat::ty::CREATURE == 0
        && (morph.is_none() || by_mana || gx_state::mutant::on("noncreature-morph-stays-down"))
    {
        return Ok(None);
    }
    if !by_mana && (own.is_some() || morph.is_some()) {
        // CR 702.37e, 702.168d: if the permanent wouldn't have its morph or
        // disguise ability were it face up (layer 6 ability removal, CR 613.1f,
        // or a copy without one, CR 708.10), it cannot be turned face up this
        // way.
        // CR 107.4e, 602.2b: its hybrid and Phyrexian symbols, announced.
        return Ok(up.zip(morph).map(|(u, c)| (c, morph_legs(prog, u))));
    }
    let made = cloaked || down(gx_view::ce::part::face_down::MANIFEST);
    if face.no_cost || !mana_way(made) {
        return Ok(None);
    }
    Ok(prog
        .spell(s.card, 0)
        .map(|sp| (sp.cost, mana_legs(prog, s.card))))
}

/// Whether a creature card face down turns up for its mana cost: only one that was manifested or cloaked (`made`,
/// CR 701.40b, 701.58b, 708.7); one that another effect put or turned face down has its own morph or disguise,
/// or no way at all. Engine point: wrong, any creature card does.
fn mana_way(made: bool) -> bool {
    made || gx_state::mutant::on("face-down-put-turns-up-for-mana")
}

/// Whether `seat` can pay `cost` for turning `slot` face up, from its pool
/// or mana potential (cached across a listing in `pot`). A turn-face-up is a
/// special action, no activated ability: what restricted mana pays for it the key `key` of its cost
/// says (CR 106.6, 116.2b, 708.7),
/// as the cost-only frame that pays it (`admit::cost_only`).
fn affordable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, key): (u8, u16),
    (slot, cost): (u16, Pips),
    pot: &mut Option<Supply>,
) -> Result<bool, StepError> {
    let admit = super::admit::cost_only(cx, (slot, key), &cost);
    let cells = mana::pool(cx.g, seat);
    if mana::plan(&cells, &cost, admit).is_some() {
        return Ok(true);
    }
    let s = match pot.as_ref() {
        Some(s) => s,
        None => {
            let s = pot.insert(Supply::of([0; gx_state::event::mana::CELLS]));
            activate::try_potential_into(cx, seat, s)?;
            s
        }
    };
    if !mana::pays(s, &cost, admit) {
        return Ok(false);
    }
    pays_from_hand(cx, seat, (slot, cost, admit))
}

/// Whether `cost` is still payable while the card in `slot` stays in `seat`'s
/// hand: no mana ability's cost takes the card a special action works from
/// there (CR 116.2, 601.2h, 118.3; `activate::held`). True at once for any
/// other object.
fn pays_from_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, cost, admit): (u16, Pips, u128),
) -> Result<bool, StepError> {
    let ab = ability_for(cost, COST_KEY, &[], false);
    let Some(h) = activate::held::for_ability(cx, seat, slot, &ab)? else {
        return Ok(true);
    };
    let mut s = Supply::of([0; gx_state::event::mana::CELLS]);
    activate::held::keeping(cx, (slot, Some(h)), |cx| {
        activate::try_potential_into(cx, seat, &mut s)
    })?;
    Ok(mana::pays(&s, &cost, admit))
}

/// [`affordable`] for a turn-up: a cost with hybrid, Phyrexian, `{X}`, or
/// non-mana parts (`legs`) is checked through the one `cost_only` path
/// (CR 107.4e, 118.3, 602.2b, 702.37e).
fn turn_up_affordable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, key): (u8, u16),
    (slot, cost, legs): (u16, Pips, &[Leg]),
    pot: &mut Option<Supply>,
) -> Result<bool, StepError> {
    affordable_legs(cx, (seat, key), (slot, cost, legs), pot)
}

/// [`affordable`] for a special action's cost with cost parts (`legs`: plot's,
/// suspend's, a turn-up's): checked through [`activate::cost_only::ready_any`]
/// (CR 107.4e, 602.2b, 118.3).
fn affordable_legs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, key): (u8, u16),
    (slot, cost, legs): (u16, Pips, &[Leg]),
    pot: &mut Option<Supply>,
) -> Result<bool, StepError> {
    if legs.is_empty() {
        return affordable(cx, (seat, key), (slot, cost), pot);
    }
    let ab = ability_for(cost, key, legs, false);
    activate::cost_only::ready_any(cx, seat, slot, &ab)
}

/// Copies the current battlefield face-down set into a `SlotWalk`.
fn face_down_walk<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> SlotWalk {
    let mut w = SlotWalk::empty();
    let v = cx.d.view();
    let set = act_sets::face_down(&v);
    let mut nz = set.mask();
    while nz != 0 {
        let k = nz.trailing_zeros() as usize;
        nz &= nz - 1;
        let word = set.word(k);
        w.insert_word(k, word);
    }
    w
}

/// Pushes the turn-face-up code for `slot` if legal and affordable; returns
/// false when `sink` stops.
fn push_turn_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    pot: &mut Option<Supply>,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    for (by_mana, kind) in [
        (false, land::action::TURN_FACE_UP),
        (true, land::action::TURN_FACE_UP_BY_MANA),
    ] {
        // Engine point (CR 701.58c): a cloaked card with morph turns up by
        // its morph cost only.
        if by_mana && gx_state::mutant::on("cloaked-morph-mana-way-unoffered") {
            break;
        }
        let Some((cost, legs)) = turn_up_cost(cx, seat, (slot, by_mana))? else {
            continue;
        };
        let key = if by_mana { COST_KEY_MANA } else { COST_KEY };
        if turn_up_affordable(cx, (seat, key), (slot, cost, legs), pot)?
            && !sink.push(code(class::SPECIAL, land::operand(slot, kind as u8)))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Appends `seat`'s turn-face-up special actions (CR 116.2b, 708.7) in
/// ascending slot order (used when the stack is nonempty).
#[inline(never)]
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    let _ = try_list(cx, seat, sink);
}

/// Fallible [`list`]: propagates view-pool capacity stalls (D5).
#[inline(never)]
pub(super) fn try_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if !any_face_down(cx) {
        return Ok(());
    }
    let mut walk = face_down_walk(cx);
    let mut pot = None;
    while let Some(slot) = walk.pop() {
        if !push_turn_up(cx, seat, slot, &mut pot, sink)? {
            return Ok(());
        }
    }
    Ok(())
}

/// Appends `seat`'s play-land and turn-face-up actions on an empty stack,
/// merged in strictly ascending slot order (canonical legal order).
#[inline(never)]
pub(super) fn list_with_lands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let mut lands = SlotWalk::empty();
    let open = land::may_play_empty(cx, seat)?;
    if open == land::Open::All {
        lands = SlotWalk::hand(cx.g, seat);
    }
    if open != land::Open::Shut {
        land::beyond_hand(cx, seat, &mut lands)?;
    }
    let mut fd = face_down_walk(cx);
    let faced = cx.env.derive.prog.features().faces;
    let mut pot = None;
    loop {
        match (lands.peek(), fd.peek()) {
            (Some(ls), Some(fs)) if ls < fs => {
                let _ = lands.pop();
                if !land::push_slot(cx, (seat, faced), ls, sink)? {
                    return Ok(());
                }
            }
            (_, Some(fs)) => {
                let _ = fd.pop();
                if !push_turn_up(cx, seat, fs, &mut pot, sink)? {
                    return Ok(());
                }
            }
            (Some(ls), None) => {
                let _ = lands.pop();
                if !land::push_slot(cx, (seat, faced), ls, sink)? {
                    return Ok(());
                }
            }
            (None, None) => return Ok(()),
        }
    }
}

/// Turns the face-down permanent in `slot` face up for `seat` by paying its
/// printed mana cost through a cost-only `Activate` frame (CR 116.2b, 116.3,
/// 701.40b, 701.58b, 708.7).
pub fn turn_face_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    _f: FrameRef,
    seat: u8,
    (slot, kind): (u16, u8),
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    let by_mana = u32::from(kind) == land::action::TURN_FACE_UP_BY_MANA;
    let key = if by_mana { COST_KEY_MANA } else { COST_KEY };
    let (cost, legs) = turn_up_cost(cx, seat, (slot, by_mana))?.ok_or(StepError::OutOfRange)?;
    if !turn_up_affordable(cx, (seat, key), (slot, cost, legs), &mut None)? {
        return Err(StepError::OutOfRange);
    }
    let inc =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.incarnation)
            .ok_or(StepError::OutOfRange)?;
    let src = ObjRef {
        slot,
        incarnation: inc,
    };
    // CR 601.2b, 602.2b: a cost with symbols to announce starts at `ANNOUNCE`.
    push_cost_frame(cx, seat, src, (key, legs))
}

/// [`push_cost_frame_at`] at stage `TOTAL`, or at `ANNOUNCE` when `legs` has
/// `{X}`, hybrid, or Phyrexian symbols to announce (CR 601.2b, 602.2b).
fn push_cost_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    (key, legs): (u16, &[Leg]),
) -> Result<(), StepError> {
    use gx_prog::spell::leg;
    let has_x = legs.iter().any(|l| l.kind == leg::X_MANA);
    let has_flex = legs.iter().any(|l| {
        matches!(
            l.kind,
            leg::FLEX_PIP | gx_prog::spell_legs::MANA_COST_OF_SOURCE
        )
    });
    // Engine point (CR 118.13c): the symbols are never announced, so each
    // hybrid symbol is paid with its first option, unasked.
    let first = if has_x || (has_flex && !gx_state::mutant::on("special-action-hybrid-unasked")) {
        stage::ANNOUNCE
    } else {
        stage::TOTAL
    };
    push_cost_frame_at(cx, seat, src, (key, first))
}

/// Pushes the cost-only `Activate` frame of a special action on `src` for
/// `seat`, whose synthetic ability is `key`'s (`activate::cost_only`), at
/// stage `first` under an undo mark: no stack object (CR 116.3).
fn push_cost_frame_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    (key, first): (u16, u16),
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
    put(
        offset_of!(CastFrame, flags),
        &[flag::NO_STACK | flag::MARKED | flag::COST_ONLY],
    );
    let h = open_mark_logged::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    put(offset_of!(CastFrame, mark), &h.0.to_le_bytes());
    if let Err(e) = cx.push(FrameKind::Activate, first, &body) {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    Ok(())
}
