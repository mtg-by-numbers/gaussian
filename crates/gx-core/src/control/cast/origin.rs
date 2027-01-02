//! `gx-core::control::cast::origin`: where a spell is cast from and where it goes (CR 601.2a, 601.2b, 608.2n, 702.34a).
//!
//! Called from four lines of the shared casting: [`list`] offers the casts
//! from another zone after the printed casts of `cast::list`,
//! [`wants_announce`] and [`announce`] pose the alternative cost the face
//! offers (CR 601.2b, 118.9), and [`leave_to`] names exile for a spell cast
//! with flashback when it leaves the stack for its owner's graveyard.
//!
//! **An alternative cost** (CR 601.2b, 118.9): a face whose
//! [`gx_prog::casting::Casting`] has [`gx_prog::casting::flag::ALTERNATIVE`]
//! gives its caster a choice at the announce stage: the printed cost
//! (`CHOOSE 0`) or the record's `pips` and `alt` leg (`CHOOSE 1`). The answer
//! is the frame's [`super::flag::ALT`]; stage `TOTAL` then locks the record's
//! `pips` through [`base`] and stage `COSTS` pays the leg.
//!
//! **Flashback** (CR 702.34a): a card whose face has a
//! [`gx_prog::casting::Casting`] with [`gx_prog::casting::flag::FLASHBACK`] is
//! offered from its owner's graveyard as a cast whose operand names the
//! cast-as mode [`FLASHBACK`] (a value of the stack object's `cast_as` byte,
//! which `PushSpell` writes from the operand). The listing tests what the
//! printed cast tests (timing, targets, the pool and what could be made pays
//! the total) with the permission's cost in place of the mana cost (CR
//! 118.9), under the battlefield's cost modifiers. The mode stays on the
//! stack object, and [`leave_to`] reads it.
//!
//! [`base`] is the cost stage `TOTAL` locks for such a spell (`cast/total.rs`
//! and `announce::x_max` call it), so a permission at its own cost is priced
//! right and `gx_compile::casting::TOTAL_HOOK` is true.
//!
//! **A permission at the card's own cost** (CR 601.3, 604.1): a card whose
//! face has a [`gx_prog::casting::Casting`] with
//! [`gx_prog::casting::Casting::yard`] is offered from its owner's graveyard
//! at its own mana cost, as a cast whose operand names the cast-as mode
//! [`YARD`], while the condition beside the record holds
//! (`affinity::holds`). It shares the printed cast's tests
//! ([`printed_testable`]) with the cost left alone; the spell is not exiled
//! when it leaves the stack, since `leave_to` names no zone for it.
//!
//! **A rule of the turn** (CR 601.3): the cards a resolving ability's rule lets the seat cast from
//! its graveyard this turn are offered as casts whose operand names the cast-as mode [`TURN`]
//! ([`turn_permit`]): the same printed tests, the same price, and no exile when they leave the
//! stack. The rule's row is a per-turn one, so it dies with the turn (CR 514.2).
//!
//! Cost: with no casting record (`has_casting` false) and no live mark, one
//! bitmap test per listing; otherwise graveyard/mark/permit scans filtered by
//! `CardMasks::yard_cast`.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::casting::Casting;
use gx_prog::side;
use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::emit::cast_as::TRANSFORMED;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::layout;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::{FLAGS, Listing, SlotWalk, costmods, flag, locked_total, operand};
use crate::control::activate::HandFor;
use crate::control::player_rules::Sources;
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// The cast-as mode of a spell cast with flashback: the cast operand's mode
/// nibble (`operand`), and then the stack object's `cast_as` byte (CR 702.34a).
/// Past the modes of `gx_state` `cast_as` (0 to 7), additive.
pub const FLASHBACK: u8 = 8;

/// The cast-as mode of a spell cast from its owner's graveyard by a
/// permission at its own mana cost (CR 601.3), held while the condition beside
/// its record does. Additive past [`FLASHBACK`]; a spell
/// cast this way stays in its owner's graveyard when it leaves the stack.
pub const YARD: u8 = 9;

/// The cast-as mode of a spell cast from its owner's graveyard by a
/// permission that a resolving ability granted until the turn ends
/// (CR 601.3, [`turn_permit`]). Additive past [`YARD`]; it costs the card's
/// own mana cost like [`YARD`], and the spell likewise stays in its owner's
/// graveyard when it leaves the stack.
pub const TURN: u8 = 10;

/// The cast-as mode of a spell cast as the aftermath half of a split card from
/// its owner's graveyard (CR 702.127a). Additive past [`TURN`]; the spell is
/// exiled instead of going anywhere else when it leaves the stack.
pub const AFTERMATH: u8 = 11;

/// The cast-as mode of a spell cast from exile by a card's impulse permission
/// (CR 601.2, 305.1, [`exile_permit`]). Additive past [`AFTERMATH`]; it costs
/// the card's own mana cost.
pub const EXILE_PERMIT: u8 = 12;

/// The cast-as mode of a spell cast from the top of its caster's library by a
/// static permission (CR 601.3, [`top_permit`]). Additive past [`AFTERMATH`] and
/// the impulse lane's 12; it costs the card's own mana cost.
pub const TOP: u8 = 13;

/// The cast-as mode of a spell cast from its caster's hand without paying its
/// mana cost by a static permission (CR 118.9, [`top_permit`]).
pub const FREE_HAND: u8 = 14;

/// The cast-as mode of a permanent spell cast from its owner's graveyard by the
/// per-type permission (CR 601.3, [`top_permit`]); the operand's face nibble
/// names the permanent type it is cast as.
pub const GRAVE_TYPE: u8 = 15;

/// The cast-as mode of a spell its madness trigger casts for its madness cost
/// (CR 702.35a, 702.35b): past the operand's nibble, so only the `Cast` frame a
/// resolution pushes writes it ([`madness`]); the spell goes where it would
/// when it leaves the stack (CR 702.35c).
pub const MADNESS: u8 = 16;

/// The cast-as mode of a retrace cast (CR 702.81a, [`retrace`]): face nibble
/// [`retrace::FACE`] under [`YARD`], which only `cast::begin` writes, past the
/// nibble like [`MADNESS`]. It costs a land discard; the spell is not exiled.
pub const RETRACE: u8 = 21;

/// The cast-as mode of a jump-start cast (CR 702.133a, [`jumpstart`]): face
/// nibble [`jumpstart::FACE`] under [`YARD`], rewritten by `cast::begin` like
/// [`RETRACE`]; it costs a discard from hand, and the spell is exiled after.
pub const JUMP_START: u8 = 24;

pub(super) mod aftermath;
mod alt_ask;
pub(super) mod alt_cast;
pub(in crate::control::cast) mod disturb;
pub(in crate::control) mod escape;
pub(crate) mod exile_permit;
pub(in crate::control) mod exile_rule;
pub(super) mod faced;
pub(crate) mod foretell;
pub(in crate::control) mod given;
pub(in crate::control::cast) mod harmonize;
pub(in crate::control::cast) mod jumpstart;
pub(super) mod madness;
#[cfg(test)]
mod modes;
pub(crate) mod permit;
pub(in crate::control::cast) mod plot;
pub(super) mod prepared;
pub(in crate::control) mod rebound;
pub(in crate::control::cast) mod retrace;
pub(crate) mod rider;
pub(in crate::control::cast) mod ruled;
pub(crate) mod spend;
pub(in crate::control::cast) mod target_match;
pub(crate) mod top_permit;
pub(in crate::control::cast) mod turn_permit;
mod yard;

pub(super) use alt_ask::alt_record;
use alt_ask::face_of;
pub(crate) use alt_ask::inactive_alt_mask;
pub(in crate::control::cast) use alt_ask::{
    alt_answer, alt_list, alt_skip, announce, designate_alt, inactive_alt_mask_for, wants_announce,
};
use target_match::Aim;

/// Appends `seat`'s casts by another way or from another zone, as
/// `class::CAST` codes, after the printed casts of `cast::list`: the cards of
/// its graveyard with a flashback permission (CR 702.34a), with a permission
/// at the card's own cost (CR 601.3), or marked by a permission a resolving
/// ability granted this turn ([`turn_permit`]), ascending by slot.
/// `rules` gives the player rules this listing found to the printed one.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    rules: &mut Option<Sources>,
    active: &mut Option<costmods::Active>,
    af: Option<&mut super::super::activate::Afford>,
) {
    let prog = cx.env.derive.prog;
    let casting = prog.has_casting();
    // CR 601.3: a live this-turn permission is a store fact, not a program
    // one, so the listing walks nothing only when neither is there.
    if !casting
        && !prog.has_aftermath()
        && !prog.has_play_permits()
        && !turn_permit::any(cx.g, prog, seat)
        && !exile_permit::any(cx.g)
    {
        return;
    }
    // One copy of the listing for a program with cost modifiers, one for a
    // program with none, as the printed listing does.
    match (prog.has_cost_mods(), cx.env.flex_pips) {
        (false, false) => {
            others::<_, _, _, _, false, false>(cx, seat, sink, casting, rules, active, af)
        }
        (true, false) => {
            others::<_, _, _, _, true, false>(cx, seat, sink, casting, rules, active, af)
        }
        (false, true) => {
            others::<_, _, _, _, false, true>(cx, seat, sink, casting, rules, active, af)
        }
        (true, true) => {
            others::<_, _, _, _, true, true>(cx, seat, sink, casting, rules, active, af)
        }
    }
}

/// The codes of a card with more than one face, whichever permission names it; `None` for any other
/// card, whose codes the caller lists, `Some(false)` when the list is full.
fn faces_of<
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
    named: (bool, bool, bool),
    by: top_permit::Kinds,
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> Option<bool> {
    if cx.env.derive.prog.layout(card) == layout::NORMAL {
        return None;
    }
    let all = faced::codes(cx, seat, (slot, card), named, (&mut *sink, &mut *memo))?;
    // CR 709.3: a static permission lets a half be cast too.
    Some(all && top_permit::faces::offer(cx, seat, (slot, card), sink, memo, by))
}

/// [`list`] over one `memo`: graveyard casting records, turn/exile permits,
/// and static play permits merged by slot (ascending modes 8, 9, 10, 13..=15).
#[inline(never)]
fn others<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    casting: bool,
    rules: &mut Option<Sources>,
    active: &mut Option<costmods::Active>,
    mut af: Option<&mut super::super::activate::Afford>,
) {
    let memo = &mut Listing::<MODS, FLEX>::new();
    memo.sources = *rules;
    let prog = cx.env.derive.prog;
    // The record and mark walks are filled in place: a walk is a bit per slot
    // of the largest layout, too wide to build and copy out at every listing.
    let mut records = SlotWalk::empty();
    if casting || prog.has_aftermath() {
        record_slots(cx, seat, casting, &mut records);
    }
    let mut marks = SlotWalk::empty();
    turn_permit::slots(cx, seat, &mut marks);
    let mut permits = SlotWalk::empty();
    exile_permit::slots(cx, seat, false, &mut permits);
    let mut offers = SlotWalk::empty();
    let granted = top_permit::offers(cx, seat, memo, &mut offers);
    if rules.is_none() {
        *rules = memo.sources;
    }
    let mut first = next_slot([&mut records, &mut marks, &mut permits, &mut offers]);
    if first.is_none() {
        return;
    }
    take_shared::<MODS, FLEX>(memo, active, af.as_deref_mut());
    while let Some((slot, [recorded, marked, permitted, offered])) = first
        .take()
        .or_else(|| next_slot([&mut records, &mut marks, &mut permits, &mut offers]))
    {
        let Some(card) = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card) else {
            continue;
        };
        let by = granted.when(offered);
        let out = (&mut *sink, &mut *memo);
        match faces_of(
            cx,
            seat,
            (slot, card),
            (recorded, permitted, marked),
            by,
            out,
        ) {
            Some(true) => continue,
            Some(false) => break,
            None => {}
        }
        let ways = (recorded, permitted, granted.when(offered));
        if !first_codes(cx, seat, (slot, card), ways, (&mut *sink, &mut *memo))
            || !converted_codes(
                cx,
                seat,
                (slot, card),
                (marked, permitted, by),
                (&mut *sink, &mut *memo),
            )
        {
            break;
        }
        // CR 601.3e: a rule may cover another face of the card alone.
        let ruled = marked
            && (prog.layout(card) == layout::NORMAL || turn_permit::names(cx, seat, (slot, 0)));
        if ruled && !turn_permit::push(cx, seat, (slot, card, 0), sink, memo) {
            break;
        }
        if permitted && !permitted_codes(cx, seat, (slot, card), ruled, (&mut *sink, &mut *memo)) {
            break;
        }
        if offered
            && !granted.is_empty()
            && !top_permit::offer(cx, seat, (slot, card), sink, memo, granted)
        {
            break;
        }
    }
    return_shared::<MODS, FLEX>(memo, active, af, cx.env.cond_read);
}

#[inline(always)]
fn take_shared<const MODS: bool, const FLEX: bool>(
    memo: &mut Listing<MODS, FLEX>,
    active: &mut Option<costmods::Active>,
    af: Option<&mut super::super::activate::Afford>,
) {
    if MODS {
        memo.active = active.take();
    }
    if let Some(af) = af {
        memo.take_afford(af);
    }
}

#[inline(always)]
fn return_shared<const MODS: bool, const FLEX: bool>(
    memo: &mut Listing<MODS, FLEX>,
    active: &mut Option<costmods::Active>,
    af: Option<&mut super::super::activate::Afford>,
    cond_read: bool,
) {
    if MODS && memo.active.is_some() {
        *active = memo.active.take();
    }
    if let Some(af) = af {
        memo.return_afford(af, cond_read);
    }
}

/// Pushes the casts of `(slot, card)` by the permissions on it, `marked` when a rule of the turn has
/// listed the card already; `false` when the sink is full. A permission that exiles the spell does not
/// hide one that doesn't (CR 601.3).
fn permitted_codes<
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
    marked: bool,
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    let plain = !marked && permit::both(cx, seat, (slot, 0));
    (!plain || turn_permit::push(cx, seat, (slot, card, 0), sink, memo))
        && exile_permit::push(cx, seat, (slot, card), sink, memo)
}

/// The first cast codes of the card `(slot, card)`: face down, then those of its casting records.
fn first_codes<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16),
    ways: (bool, bool, top_permit::Kinds),
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    let down = cx.env.derive.prog.has_face_down_cast(at.1);
    (!down || face_down_codes(cx, seat, at, ways, (&mut *sink, &mut *memo)))
        && (!ways.0 || record_codes(cx, seat, at, sink, memo))
}

/// The face-down casts of the card `(slot, card)`, which has morph or disguise: from wherever it may be
/// cast (CR 702.37c, 702.168a), so by what the card was given, by a permission that names it, and by the
/// static permissions. They are first of its codes; `false` when the sink is full.
#[cold]
#[inline(never)]
fn face_down_codes<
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
    (recorded, permitted, kinds): (bool, bool, top_permit::Kinds),
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    use gx_state::event::emit::cast_as::FACE_DOWN;
    let own = permitted && exile_permit::face_down(cx, seat, slot)
        || recorded && given::given_down(cx, (slot, card), gx_prog::casting::Casting::yard);
    // CR 601.2f: by a permission whose spells cost more, that much beside the {3}.
    let more = (permitted && !own)
        .then(|| exile_permit::beside(cx, seat, slot))
        .flatten();
    let more = more.is_some_and(|c| {
        top_permit::down_for_cost(cx, seat, (slot, card), memo, c).unwrap_or(false)
    });
    if (more || own && super::facedown::castable(cx, seat, (slot, card), memo))
        && !sink.push(code(class::CAST, operand(slot, 0, FACE_DOWN)))
    {
        return false;
    }
    if !kinds.is_empty()
        && !top_permit::face_down(cx, seat, (slot, card), &mut *sink, &mut *memo, kinds)
    {
        return false;
    }
    !(recorded && given::face_down(cx, seat, (slot, card), memo))
        || sink.push(code(class::CAST, operand(slot, retrace::DOWN, FACE_DOWN)))
}

/// The More Than Meets the Eye converted cast of `(slot, card)` from exile or a graveyard when a
/// non-alternative permission lets `seat` cast its back face there (CR 702.162a, 601.3e, 118.9a);
/// `false` when the sink is full.
#[cold]
#[inline(never)]
fn converted_codes<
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
    (marked, permitted, kinds): (bool, bool, top_permit::Kinds),
    (sink, memo): (&mut Sink, &mut Listing<MODS, FLEX>),
) -> bool {
    let prog = cx.env.derive.prog;
    if (!marked && !permitted && kinds.is_empty())
        || prog.layout(card) != layout::TRANSFORMING
        || disturb::converted_record(prog, card).is_none()
        // Engine point (CR 702.162a): wrong, More Than Meets the Eye only works from hand/command.
        || gx_state::mutant::on("mtmte-hand-and-command-only")
    {
        return true;
    }
    let permit_ok = permitted
        && exile_permit::price_of(cx, seat, (slot, disturb::FACE))
            .is_some_and(|p| p != super::price::TWO);
    let turned = marked && turn_permit::names(cx, seat, (slot, disturb::FACE));
    if permit_ok || turned {
        memo.held = if permit_ok {
            exile_permit::held_any(cx, seat, (slot, disturb::FACE))
        } else {
            spend::Spend::No
        };
        let ok = disturb::converted_castable_in_zone(cx, seat, (slot, card), (false, false), memo)
            .unwrap_or(false);
        memo.held = spend::Spend::No;
        if ok && !sink.push(code(class::CAST, operand(slot, disturb::FACE, TRANSFORMED))) {
            return false;
        }
    }
    kinds.is_empty() || top_permit::converted(cx, seat, (slot, card), sink, memo, kinds)
}

/// The cast-as mode of its own that face `face` of the card in `slot`, cast from a graveyard, has on the stack:
/// a half's, an inset's or a prototyped card's (CR 709.3, 716.3, 719.3).
fn own_mode<G: gx_state::event::EmitStore + ?Sized>(
    prog: &dyn gx_view::derive::Program,
    g: &mut G,
    (slot, face): (u16, u8),
) -> Option<u8> {
    let card = g.regions().slots.get(usize::from(slot))?.card;
    let at = |i| top_permit::faces::option(prog, (card, true), i).filter(|&(f, _)| f == face);
    let (_, own) = (0..3).filter(|_| face != 0).find_map(at)?;
    (own != gx_state::event::emit::cast_as::NORMAL).then_some(own)
}

/// The next slot of four ascending walks (casting records, this turn's marks,
/// impulse permits and the static permissions' offers), taken from each that
/// holds it.
fn next_slot(mut walks: [&mut SlotWalk; 4]) -> Option<(u16, [bool; 4])> {
    let least = walks.iter_mut().filter_map(|w| w.peek()).min()?;
    let mut hit = [false; 4];
    for (h, w) in hit.iter_mut().zip(walks) {
        if w.peek() == Some(least) {
            w.pop();
            *h = true;
        }
    }
    Some((least, hit))
}

/// Adds to `walk` every slot [`list`] looks at for `seat`: cards outside its hand with a permission.
#[cold]
#[inline(never)]
pub(in crate::control) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) {
    let casting = cx.env.derive.prog.has_casting();
    record_slots(cx, seat, casting, walk);
    turn_permit::slots(cx, seat, walk);
    exile_permit::slots(cx, seat, false, walk);
    top_permit::offers(cx, seat, &mut Listing::<false, false>::new(), walk);
}

/// Adds `seat`'s graveyard slots with a casting record or aftermath to `walk`, and its cards in exile
/// with a permission of their own.
fn record_slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    casting: bool,
    walk: &mut SlotWalk,
) {
    if cx.env.derive.prog.side_flags() & side::flag(side::EXILE_OWN) != 0 {
        yard::exiled(cx, seat, walk);
    }
    let given = given::any(cx);
    let gives = crate::control::player_rules::can_give(cx.env.derive.prog);
    let r = cx.g.regions();
    let yard = zone::segment(
        r.order,
        r.zones,
        r.index,
        zone::graveyard(usize::from(seat)),
    );
    if yard.is_empty() {
        return;
    }
    let prog = cx.env.derive.prog;
    let mask = prog.card_masks().map(|m| m.yard_cast);
    let after = prog.has_aftermath();
    for &s in yard {
        let record = r.slots.get(usize::from(s)).is_some_and(|x| {
            // What a card is given may be for the face-down card alone (CR 601.3e): it is asked there.
            if given
                && given::has(
                    prog,
                    &cx.d.view(),
                    s,
                    gx_prog::casting::Casting::cast_from_yard,
                )
                || gives && prog.has_face_down_cast(x.card)
            {
                return x.status & (status::TOKEN | status::COPY) == 0;
            }
            x.status & (status::TOKEN | status::COPY) == 0
                && !mask.is_some_and(|b| !gx_view::ce::part::CardMasks::has(b, x.card))
                && ((casting
                    && chars::casting_active(prog, x.card, 0)
                        .any(gx_prog::casting::Casting::cast_from_yard))
                    || (after && aftermath::has(prog, x.card)))
        });
        if record {
            walk.insert(s);
        }
    }
}

/// The cast codes of the card in `slot` with a casting record, ascending by
/// mode; `false` when the sink is full.
fn record_codes<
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
    let own =
        |cx: &mut Ctx<'_, '_, J, L, G, C>, memo: &mut Listing<MODS, FLEX>, sink: &mut Sink| {
            let owed = yard::yard_castable(cx, seat, (slot, card), memo).unwrap_or(false);
            !owed || sink.push(code(class::CAST, operand(slot, 0, YARD)))
        };
    // Every other way to cast is of the graveyard (CR 702.34a, 702.81a, 702.138a).
    if yard::in_exile(cx, slot) {
        return own(cx, memo, sink);
    }
    if !given::own_others(cx, seat, (slot, card), (&mut *sink, &mut *memo)) {
        return false;
    }
    // CR 702.146a: transformed, for the disturb cost.
    let dist = disturb::castable(cx, seat, (slot, card), memo).unwrap_or(false);
    if dist && !sink.push(code(class::CAST, operand(slot, disturb::FACE, TRANSFORMED))) {
        return false;
    }
    // 702.34a: from the graveyard, as a spell of its printed face, for the
    // cost of the permission (118.9). 601.3: likewise by a permission at the
    // card's own cost, while its condition holds.
    let flash = flashback_castable(cx, seat, (slot, card), memo).unwrap_or(false);
    if flash && !sink.push(code(class::CAST, operand(slot, 0, FLASHBACK))) {
        return false;
    }
    // CR 113.10: escape, harmonize and mayhem the card was given.
    if !given::costed::push(cx, seat, (slot, card), sink, memo) || !own(cx, memo, sink) {
        return false;
    }
    // CR 702.81a, 702.133a: retrace and jump-start from the owner's graveyard (face nibbles 1 and 2).
    if !given::ways(cx, seat, (slot, card), false, (&mut *sink, &mut *memo)) {
        return false;
    }
    // CR 702.138a: escape from the owner's graveyard (face nibble 3).
    let esc = escape::castable(cx, seat, (slot, card), memo).unwrap_or(false);
    if esc && !sink.push(code(class::CAST, operand(slot, escape::FACE, YARD))) {
        return false;
    }
    // CR 702.34a, 113.10: a flashback the card was given (face nibbles 4 to 6).
    given::push(cx, seat, (slot, card), sink, memo)
        && given::ways(cx, seat, (slot, card), true, (sink, memo))
}

/// Whether `seat` may cast the card `(slot, card)` of its graveyard with
/// flashback now: the printed cast's tests with the permission's cost in the
/// spell (CR 118.9), see [`printed_testable`].
fn flashback_castable<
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
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let Some(mut spell) = prog.spell(card, 0) else {
        return Ok(false);
    };
    let Some(record) = chars::casting_active(prog, card, 0).find(|c| c.flashback()) else {
        return Ok(false);
    };
    let printed = prog.face(card, 0);
    let printed_cost = record.flags & gx_prog::casting::flag::PRINTED != 0;
    // CR 118.6: flashback equal to a no-cost card's mana cost is unpayable.
    if printed.no_cost && printed_cost {
        return Ok(false);
    }
    spell = record.price(spell);
    let way = (!printed_cost).then_some(super::Way::Yard(0, FLASHBACK));
    memo.way = way;
    let paid = memo.with_leg(cx, (seat, slot, 0), &record.alt, |cx, memo| {
        printed_testable(cx, seat, (slot, card), &spell, memo, printed_cost, 0)
    });
    memo.way = None;
    let paid = paid?;
    if !paid {
        // CR 702.180a: with a creature tapped, harmonize costs less.
        return if record.harmonize() {
            let way = ((0, FLASHBACK), false);
            harmonize::castable::<_, _, _, _, MODS, FLEX>(cx, seat, (slot, card, 0), &spell, way)
        } else {
            Ok(false)
        };
    }
    if record.alt.kind == 0 {
        return Ok(true);
    }
    let (id, l) = ((slot, card), &record.alt);
    let beside = alt_cast::flashback_leg::<_, _, _, _, MODS, FLEX>(cx, seat, id, &spell, l)?;
    // CR 118.3, 601.2h: that part and the mana can want the same life or object.
    memo.way = way;
    let ok = beside && !memo.denied(cx, (seat, slot, 0));
    memo.way = None;
    Ok(ok)
}

/// [`printed_testable`] over a fresh [`Listing`] dispatched by the program's
/// cost-modifier and flex-pip flags (CR 601.2, 608.2g).
pub(in crate::control::cast) fn testable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16),
    spell: &Spell<'_>,
    printed_cost: bool,
    face: u8,
) -> Result<bool, StepError> {
    macro_rules! run {
        ($m:expr, $f:expr) => {{
            let mut l = Listing::<$m, $f>::new();
            l.held = top_permit::let_by_effect(cx);
            if printed_cost {
                let at = (at.0, at.1, face);
                return Ok(own_ways(cx, seat, at, spell, &mut l));
            }
            printed_testable(cx, seat, at, spell, &mut l, false, face)
        }};
    }
    match (
        cx.env.derive.prog.has_cost_mods(),
        cx.env.flex_pips && printed_cost,
    ) {
        (false, false) => run!(false, false),
        (true, false) => run!(true, false),
        (false, true) => run!(false, true),
        (true, true) => run!(true, true),
    }
}

/// The tests a graveyard cast permission shares with the printed cast, the
/// total `spell` already carrying the cost its permission names: the printed
/// cast's timing (CR 117.1a, 307.5), any required additional cost (CR 601.2b,
/// 118.3, 118.8, 118.9d), a legal candidate for every target (CR 601.2c) and
/// a total payable from the pool and what could be made (CR 601.2g), under
/// the battlefield's cost modifiers (CR 601.2f).
#[inline(always)]
fn printed_testable<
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
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    printed_cost: bool,
    face: u8,
) -> Result<bool, StepError> {
    printed_testable_for(cx, seat, (slot, card, face), spell, memo, (printed_cost, 0))
}

/// Whether a face of a card may be cast now by a permission that leaves the cost to the card: for its mana cost,
/// that `spell` carries, or as from a hand for an alternative cost of its own, or kicked (CR 601.2b, 601.3, 118.9).
/// Every such permission asks this, whatever the zone; one that names the cost asks [`printed_testable`] (CR
/// 118.9a). What it says of the mana holds for each of the ways (`any_type::how`, CR 609.4b).
fn own_ways<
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
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    own_ways_of(cx, seat, (slot, card, face), spell, memo, (true, true))
}

/// [`own_ways`] of those the caller leaves: the mana cost or one that a rule gives, and an alternative cost of the
/// card's own. A card without a mana cost is cast for one of the others alone (CR 118.6a).
fn own_ways_of<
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
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    (printed, alt): (bool, bool),
) -> bool {
    // CR 118.6, 118.6a: a face with no mana cost has none to pay, but it may be cast for another cost it has.
    let prog = cx.env.derive.prog;
    let none = prog.face(card, face).no_cost;
    // Engine point (CR 118.6a, wrong): from anywhere but a hand such a card is not castable at all.
    if none && gx_state::mutant::on("no-mana-cost-no-way-from-another-zone") {
        return false;
    }
    // CR 118.3, 601.2h: with retrace or jump-start the card's own cost can want the same card of the hand.
    if printed
        && !none
        && printed_testable(cx, seat, (slot, card), spell, memo, true, face).unwrap_or(false)
        && !(given::discards_too(memo.way) && memo.denied(cx, (seat, slot, face)))
    {
        return true;
    }
    let instant = spell.timing == Timing::Instant;
    // Engine point (CR 118.9, wrong): a permission lets the card be cast for its mana cost alone.
    let given = printed && ruled::any(prog);
    (alt || given)
        && prog.has_casting()
        && !gx_state::mutant::on("permit-leaves-the-mana-cost-alone")
        && alt_cast::alt_castable(
            cx,
            seat,
            slot,
            (card, true),
            face,
            memo,
            (instant, alt, given),
        )
        .unwrap_or(false)
}

/// `printed_testable` for branch `mode`: `0` printed, `1` alt, `2` kicked (CR 118.9, 702.33d).
/// A spell that asks for less once kicked is asked about kicked too, whatever it is cast from and for whatever cost
/// ([`super::kick::easier`]; CR 118.9d, 601.2b).
pub(super) fn printed_testable_for<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    branch: (bool, u8),
) -> Result<bool, StepError> {
    if testable_from(cx, seat, at, spell, memo, branch)? {
        return Ok(true);
    }
    // Engine point (CR 118.9d, wrong): only a card in a hand is cast kicked for the target it then has.
    let bare = super::kick::easier(cx.env.derive.prog, spell).filter(|s| {
        s.modes != spell.modes || !gx_state::mutant::on("kicked-for-a-target-from-a-hand-only")
    });
    let Some(bare) = bare else {
        return Ok(false);
    };
    let as_kicked = if branch.1 == 0 { 2 } else { branch.1 };
    let was = core::mem::replace(&mut memo.kicked, true);
    let ok = super::kick::any_paid(cx, seat, at, &bare, memo, (branch.0, as_kicked));
    memo.kicked = was;
    ok
}

/// [`printed_testable_for`] of `spell` as it stands.
/// A card cast from `seat`'s own graveyard is held back from the cost legs of
/// its mana abilities while it is tested ([`Listing::hold`], CR 601.2a).
pub(super) fn testable_from<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    branch: (bool, u8),
) -> Result<bool, StepError> {
    let here = cx.g.regions().slots.get(usize::from(at.0)).map(|s| s.zone);
    // Branch 2 is the printed cost with a kicker; for another cost the caller has said so.
    let kicked = memo.kicked || branch.1 == 2;
    // A cast from the caster's own graveyard by a way of its own is asked about as that way ([`Way::Yard`]).
    let own = match memo.way {
        // Engine point (CR 601.2g, 601.2h): wrong, nobody asks about a cast from the hand.
        None => {
            !escape::unasked()
                && (here != Some(zone::hand(usize::from(seat)))
                    || !gx_state::mutant::on("hand-cast-price-unasked"))
        }
        Some(super::Way::Yard(..)) => false,
        Some(_) => kicked,
    };
    let was = memo.placed;
    if own || here.is_some_and(|z| super::twice::unpriced(cx.g, seat, z)) {
        // CR 601.2g, 601.2h: the payment is one question wherever the card is, at the price it has here.
        memo.placed = Some(super::Placed::of(spell, branch.0, kicked));
    }
    let ok = testable_there(cx, seat, at, spell, memo, branch);
    memo.placed = was;
    ok
}

/// The part that is no mana of the kicker that a cast is asked about with, whose mana beside its cost is `more` (CR 702.33a): one kicker of a face has
/// such a part, and with two of them the mana says which it is.
#[cold]
pub(super) fn kick_part(
    prog: &dyn gx_view::derive::Program,
    (card, face): (u16, u8),
    more: &Pips,
) -> Option<gx_prog::spell::Leg> {
    let kicks = || chars::casting_active(prog, card, face).filter(|c| c.is_kick());
    let own = prog.spell(card, face)?.additional;
    let paid = |c: &&gx_prog::casting::Casting| {
        let mut left = more.iter().zip(own).zip(c.pips);
        kicks().count() == 1 || left.all(|((s, o), p)| *s >= o.saturating_add(p))
    };
    kicks()
        .filter(|c| c.alt.kind != 0)
        .find(paid)
        .map(|c| c.alt)
}

/// [`testable_from`] with the price of the cast noted.
#[inline(always)]
fn testable_there<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    branch: (bool, u8),
) -> Result<bool, StepError> {
    let here = cx.g.regions().slots.get(usize::from(at.0)).map(|s| s.zone);
    // What the mana is for, unless the way it is cast already said so.
    let known = cx.env.hand_for.is_of(at.0);
    if here != Some(zone::graveyard(usize::from(seat))) {
        if known {
            return testable_here(cx, seat, at, spell, memo, branch);
        }
        let asked = memo.ask_for(cx, seat, at.0, at.2)?;
        let ok = testable_here(cx, seat, at, spell, memo, branch);
        memo.asked_for(cx, asked);
        return ok;
    }
    let was = cx.env.hand_for;
    if !known {
        let (slot, _, face) = at;
        cx.env.hand_for = HandFor::Cast { slot, face };
    }
    let ok = memo
        .hold(cx, seat, at.0)
        .and_then(|()| testable_here(cx, seat, at, spell, memo, branch));
    memo.release();
    cx.env.hand_for = was;
    ok
}

/// [`printed_testable_for`] against the potential `memo` holds now, a choice of costs paid in any of its ways
/// (CR 601.2b, 118.8).
fn testable_here<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16, u8),
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    branch: (bool, u8),
) -> Result<bool, StepError> {
    if !cx.env.has_casting {
        return testable_way(cx, seat, at, (spell, 0), memo, branch);
    }
    let id = (seat, at.0, at.1, at.2);
    super::required_cost::any_way(cx, memo, id, |cx, memo, way| {
        testable_way(cx, seat, at, (spell, way), memo, branch)
    })
}

fn testable_way<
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
    (spell, way): (&Spell<'_>, u8),
    memo: &mut Listing<MODS, FLEX>,
    (printed_cost, mode): (bool, u8),
) -> Result<bool, StepError> {
    let printed = cx.env.derive.prog.face(card, face);
    // CR 601.3: the card's own cast restriction binds every way to cast it.
    // CR 205.4e: a legendary instant or sorcery needs a legendary creature or planeswalker.
    if (cx.env.has_casting && !super::turn_bound::allows(cx, (seat, slot), (card, face))?)
        || !super::legend::legendary_allowed(cx, seat, printed.types, printed.supertypes)?
    {
        return Ok(false);
    }
    // CR 601.3e, 702.8a: a flash permission applies to every way of casting,
    // the card's own flash-for record (CR 601.3c) included.
    let mut ff = None;
    if spell.timing == Timing::Sorcery && printed.keywords & gx_view::chars::kw::FLASH == 0 {
        let (who, records) = ((card, face), cx.env.has_casting);
        let ok = super::flash_for::timely(cx, memo, (seat, slot), who, (records, spell), &mut ff)?;
        let open = memo.window.is_some_and(|w| w.0);
        if !ok || (!open && gx_state::mutant::on("flashback-ignores-flash-permission")) {
            return Ok(false);
        }
    }
    let spell = ff.as_ref().unwrap_or(spell);
    // CR 601.2b, 118.3, 118.8, 118.9d: a required additional cost nothing can pay is no cast; the
    // mana of the way that is asked about is in the total before target and mana pricing.
    let (mut own, mut tap, id) = (None, None, (seat, slot, card, face));
    let symbols = memo.symbols(cx.env.derive.prog, (card, face), printed_cost);
    let how = (&mut own, &mut tap, Some(symbols));
    if cx.env.has_casting
        && !gx_state::mutant::on("origin-additional-cost-unchecked")
        && !super::required_cost::listed(cx, id, (spell, way), how)?
    {
        return Ok(false);
    }
    // CR 700.2h: a spell that must pay for one of its modes.
    let ok = match super::mode_cost::origin(cx, memo, id, (spell, &own), printed_cost)? {
        Some(ok) => ok,
        None => {
            let spell = own.unwrap_or(*spell);
            walk_pays(cx, memo, id, spell, (printed_cost, mode, tap))?
        }
    };
    let spell = own.as_ref().unwrap_or(spell);
    // CR 118.8: a cost beside the spell's own is in one question with it, whichever way it is cast.
    if ok
        && cx.env.cost_for.is_some()
        && let Some(paid) = top_permit::cost::beside_paid(cx, memo, id, (spell, way, printed_cost))?
    {
        return Ok(paid);
    }
    let twice = |cx| super::twice::elsewhere(cx, memo, id, (spell, way, printed_cost));
    Ok(ok && !twice(cx))
}

/// Whether the walk that `memo` holds pays for the cast of `spell`, the total of its way in it, `tap` as
/// [`super::required_cost::listed`] sets it; and its targets are there (CR 601.2c, 601.2f, 601.2g).
fn walk_pays<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    id: (u8, u16, u16, u8),
    mut spell: Spell<'_>,
    (printed_cost, mode, tap): (bool, u8, Option<u8>),
) -> Result<bool, StepError> {
    let ((seat, slot, card, face), spell) = (id, &mut spell);
    let at = (slot, card, face);
    // CR 601.2b, 601.2c, 734: priced at the least X that leaves a target.
    if !super::candidates::feasible_branch(cx, spell, (slot, seat), (card, face), mode)?
        || !super::required_cost::check_tap(cx, memo, id, spell, (false, printed_cost, tap))?
    {
        return Ok(false);
    }
    if MODS {
        let opt = costmods::PayOpt {
            printed_cost,
            branch: costmods::eased::Branch::of(mode),
            ..costmods::PayOpt::PRINTED
        };
        let ok = costmods::pays(cx, memo, seat, (slot, card, face), spell, opt)?;
        // CR 601.2c, 601.2f, 601.2h: a target it needs may add a cost that cannot be paid.
        let way = costmods::taxed::Way {
            branch: mode,
            printed_cost,
            ..costmods::taxed::Way::PRINTED
        };
        return Ok(ok && !costmods::taxed::listing_refuses(cx, memo, id, spell, way)?);
    }
    if !memo.has_pot() {
        memo.fill_pot(cx, seat)?;
    }
    let red = listed_reduction(cx, seat, slot, (card, face))?;
    // CR 609.4b: other mana may pay for some of the total, wherever the card is cast from.
    let any = top_permit::listed(cx, memo, seat, (slot, card, face))?;
    let symbols = memo.symbols(cx.env.derive.prog, (card, face), printed_cost);
    let paid = (spell as &Spell<'_>, symbols);
    if let Some(ok) = super::flex::listing_plain(cx, memo, seat, at, paid, &red, None) {
        return Ok(ok);
    }
    let admit = super::super::admit::spell_to_be(cx, seat, (slot, card, face), None) | any.admit();
    let t = locked_total(spell, &red);
    Ok(memo.pays_at(cx, seat, &t, admit)?
        || (cx.env.has_casting
            && super::convoke::pays_slow_skip(
                cx,
                (seat, Some(slot)),
                (card, face),
                memo.supply(),
                &t,
                admit,
            )?)
        || ((memo.way.is_some() || memo.placed.is_some())
            && super::list_help::judged(cx, memo, seat, (slot, card, face, 0), (&t, admit, false))))
}

/// The spell's own fixed reduction, "this spell costs {N} less" (CR 601.2f,
/// 118.7): the sum of the face's non-`counted()` reduction records, zero for
/// a program with no casting record (one program read).
pub(super) fn self_reduction(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> Pips {
    let mut red: Pips = [0; 8];
    if prog.has_casting() {
        for c in chars::casting_active(prog, card, face).filter(|c| {
            c.reduces() && !c.counted() && !c.targets_match() && !c.tally() && !c.by_value()
        }) {
            for (r, p) in red.iter_mut().zip(c.pips) {
                *r = r.saturating_add(p);
            }
        }
    }
    red
}

/// The spell's own reduction (CR 601.2f, 118.7, 702.41a): [`self_reduction`]
/// plus [`super::affinity::reduction`], for the card in `slot`. Zero with one
/// program read when the program has no casting record.
#[inline]
pub(super) fn own_reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    if !cx.env.has_casting {
        return Ok([0; 8]);
    }
    own_reduction_slow(cx, seat, slot, (card, face), Aim::Chosen)
}

/// [`own_reduction`] for a card a listing tests where it could be cast from:
/// its own "costs less" works there, not only on the stack (CR 113.6e).
#[inline]
pub(super) fn listed_reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    if gx_state::mutant::on("own-reduction-not-in-hand") {
        return Ok([0; 8]);
    }
    if !cx.env.has_casting {
        return Ok([0; 8]);
    }
    own_reduction_slow(cx, seat, slot, (card, face), Aim::Any)
}

#[inline(never)]
fn own_reduction_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
    aim: Aim,
) -> Result<Pips, StepError> {
    if !cx
        .env
        .derive
        .prog
        .casting(card, face)
        .iter()
        .any(|c| !c.splice())
        && !harmonize::given(cx, slot)
    {
        return Ok([0; 8]);
    }
    let mut red = untargeted_reduction(cx, seat, slot, (card, face))?;
    // CR 601.2c, 601.2f: a reduction read from the spell's target.
    target_match::add(cx, seat, slot, (card, face), aim, &mut red)?;
    Ok(red)
}

/// [`own_reduction`] without what is read from the spell's target.
pub(super) fn untargeted_reduction<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    (card, face): (u16, u8),
) -> Result<Pips, StepError> {
    let mut red = self_reduction(cx.env.derive.prog, card, face);
    let aff = super::affinity::reduction(cx, seat, slot, (card, face))?;
    for (r, p) in red.iter_mut().zip(aff) {
        *r = r.saturating_add(p);
    }
    let recs = cx.env.derive.prog.casting(card, face);
    let (mut cheaper, mut harmonize) = (None, false);
    for c in recs {
        if c.cheaper() {
            cheaper = cheaper.or(Some(c));
        }
        harmonize |= c.harmonize();
    }
    // CR 601.2f: the optional cost that was announced makes the spell cost less.
    if let Some(c) = cheaper
        // Engine point (CR 601.2f): wrong, the optional cost is paid and the price stays.
        && !gx_state::mutant::on("paid-option-cuts-nothing")
    {
        // Not a spell yet, it has what it is asked about with.
        let asked = cx.env.option_for.filter(|o| o.0 == slot);
        let bits = asked.map_or_else(|| super::kick::said(cx.g, slot), |o| o.1);
        super::required_cost::add(&mut red, &c.taken_off(bits));
    }
    if harmonize || harmonize::given(cx, slot) {
        harmonize::reduction(cx, slot, &mut red)?;
    }
    Ok(red)
}

/// The record whose cost a cast of face `face` of `card` in mode `mode`, for its alternative cost if
/// `alt`, pays in place of the mana cost (CR 118.9); `None` where it pays the mana cost, or a cost that
/// stands in no record.
pub(super) fn instead(
    prog: &dyn gx_view::derive::Program,
    (card, face, mode): (u16, u8, u8),
    alt: bool,
) -> Option<&Casting> {
    if alt {
        return alt_record(prog, card, face).map(|(_, c)| c);
    }
    let c = match mode {
        FLASHBACK => chars::casting_active(prog, card, face).find(|c| c.flashback()),
        escape::CAST_AS => escape::record(prog, card, face),
        TRANSFORMED => {
            disturb::record(prog, card).or_else(|| disturb::converted_record(prog, card))
        }
        _ => None,
    };
    c.filter(|c| c.flags & gx_prog::casting::flag::PRINTED == 0)
}

/// Whether a cast of face `face` of `card` in mode `mode` pays a cost without `{X}` in place of
/// the mana cost, so that X is 0 for a spell with `{X}` (CR 107.3b, 118.9). The compile path
/// refuses `{X}` in a foretell cost.
#[cold]
#[inline(never)]
pub(super) fn x_unpaid(prog: &dyn gx_view::derive::Program, id: (u16, u8, u8)) -> bool {
    // Engine point (CR 107.3b, wrong): X is announced for the mana cost, whatever is paid.
    if gx_state::mutant::on("yard-cost-announces-x") {
        return false;
    }
    // Engine point (CR 107.3a, wrong): the X of a flashback cost is taken as 0.
    let unread = id.2 == FLASHBACK && gx_state::mutant::on("yard-cost-x-unread");
    unread || id.2 == foretell::CAST_AS || instead(prog, id, false).is_some_and(|c| c.x == 0)
}

/// Whether the cast of the spell in `slot` in frame `f`, whose flags are `fl`, pays for no `{X}` of the mana cost,
/// whatever X is: it is free, or the cost paid in its place has none (CR 107.3b, 118.9).
#[inline]
pub(super) fn pays_no_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    slot: u16,
    fl: u8,
) -> bool {
    if fl & flag::ALT == 0 {
        return fl & flag::FREE != 0 || ruled::of_frame(cx, f).is_some();
    }
    let s = cx.g.regions().slots.get(usize::from(slot));
    let prog = cx.env.derive.prog;
    let c = s.and_then(|s| instead(prog, (s.card, s.face, s.cast_as), true));
    c.is_none_or(|c| c.x == 0)
}

/// Takes the `{X}` out of `spell`, the one in `slot` on the stack, where the cost it is cast for
/// has none ([`x_unpaid`]): no X is announced and none is paid.
#[inline(always)]
pub(super) fn own_x<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
    spell: &mut Spell<'_>,
) {
    if spell.x != 0 {
        own_x_of(g, prog, slot, spell);
    }
}

#[cold]
#[inline(never)]
fn own_x_of<G: gx_state::event::EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    slot: u16,
    spell: &mut Spell<'_>,
) {
    if let Some(s) = g.regions().slots.get(usize::from(slot))
        && x_unpaid(prog, (s.card, s.face, s.cast_as))
    {
        spell.x = 0;
    }
}

/// The cost stage `TOTAL` locks as the mana cost of spell `o` (CR 118.6,
/// 118.9, 601.2f): the cost its alternative cost names when the caster took
/// it (CR 601.2b, 118.9), the cost its flashback permission names when it was
/// cast with flashback, the card's own when a permission at its own cost cast
/// it (CR 601.3), else the spell's own; `None` when that cost is unpayable
/// (a face with no mana cost and no explicit alternative cost). `cast/total.rs`
/// and `announce::x_max` read it.
pub(super) fn base<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Option<Pips> {
    let prog = cx.env.derive.prog;
    let Some((card, face, as_)) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| (s.card, s.face, s.cast_as))
    else {
        return Some(spell.cost);
    };
    // CR 708.4: a face-down cast costs {3} whatever the card's own cost.
    if as_ == gx_state::event::emit::cast_as::FACE_DOWN {
        return Some(super::facedown::COST);
    }
    // CR 702.35b, 118.9: a madness cast pays the madness cost.
    if as_ == MADNESS {
        return madness::cost(cx.g, prog, (o.slot, card, face), spell);
    }
    if as_ == foretell::CAST_AS {
        return foretell::cost(prog, card, spell);
    }
    if exile_permit::for_two(cx.g, o.slot) {
        return Some(exile_permit::instead(cx.g, prog, o.slot, spell.cost));
    }
    // CR 601.2b, 118.9: another cost replaces the mana cost, one that a rule gives too.
    if let Some(c) = ruled::paid(cx, f, o) {
        return Some(in_place(c.pips, spell.cost));
    }
    let alt = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ALT != 0;
    if let Some(c) = instead(prog, (card, face, as_), alt) {
        // The wrong engine (point `escape-printed-cost`) pays the printed cost.
        let wrong = as_ == escape::CAST_AS && gx_state::mutant::on("escape-printed-cost");
        return Some(if wrong {
            spell.cost
        } else {
            in_place(c.pips, spell.cost)
        });
    }
    // CR 601.3, 118.6, 702.34a, 702.81a: any other way costs the card's own mana cost, so a face with
    // none is unpayable.
    (!prog.face(card, face).no_cost).then(|| super::fused_cost::paid(prog, card, as_, spell.cost))
}

/// The mana of the cost `other` that is paid rather than the mana cost `own` (CR 118.9).
fn in_place(mut other: Pips, own: Pips) -> Pips {
    // Engine point (CR 118.9): wrong, it is paid on top of the mana cost.
    if gx_state::mutant::on("alternative-cost-added") {
        for (n, m) in other.iter_mut().zip(own) {
            *n = n.saturating_add(m);
        }
    }
    other
}

/// The zone a spell in slot `s` leaves the stack for instead of its owner's
/// graveyard (CR 608.2n), when the way it was cast says so: exile for a
/// spell cast with flashback (CR 702.34a) or as an aftermath half
/// (CR 702.127a), whether it resolved, was
/// countered or had no legal target. A copy of such a spell was not cast
/// (CR 707.10), so it keeps the graveyard (where it ceases to exist).
pub(crate) fn leave_to_slot(
    s: &gx_state::store::d01_store_identity_zones::Slot,
    n: usize,
) -> Option<u8> {
    // The wrong engine (scoped point `MadnessSpellExiled`) exiles a spell cast
    // for its madness cost as it leaves the stack (CR 702.35c).
    let mad = s.cast_as == MADNESS && gx_state::mutant::on("madness-spell-exiled");
    // The wrong engine (point `jump-start-spell-not-exiled`) lets a jump-start
    // spell go to the graveyard like any other (CR 702.133a).
    let jump = s.cast_as == JUMP_START && !gx_state::mutant::on("jump-start-spell-not-exiled");
    ((aftermath::exiled_cast(s.cast_as) || jump || mad)
        && s.status & (status::TOKEN | status::COPY) == 0)
        .then(|| zone::exile(n))
}

/// [`leave_to_slot`] for spell `o` in `cx`.
pub(crate) fn leave_to<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Option<u8> {
    let r = cx.g.regions();
    leave_to_slot(r.slots.get(usize::from(o.slot))?, r.n)
}
