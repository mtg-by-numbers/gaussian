//! `gx-core::control::activate` abilities worked from a hand or a graveyard (CR 702.29, 702.84a, 602.2, 113.6b).
//!
//! A card in a hand has no abilities of its own (CR 113.6b) except the ones
//! that say they work from there, and cycling does (CR 702.29a). The program
//! names them: `Program::hand_abilities(card, face)` is a bit per ability
//! index of the face (a card in a hand has its printed face: no copy, no
//! face-down state), and `Program::has_hand_abilities` is false for a
//! program with none, which is every listing's one bool.
//!
//! [`list`] appends, in slot then index order, each such ability of a card
//! in `seat`'s hand that is ready now (the listing's one [`Afford`]: the pool
//! or the seat's potential pays its mana, and its cost parts are payable,
//! `super::ready_in`). It runs only for `class::ACTIVATE` and has the
//! instant timing the ability gives (CR 602.2). The `Activate` frame then
//! runs as for a permanent: propose, total, the mana window, pay, the costs
//! (the discard of the source itself is a `leg::DISCARD` the frame pays at
//! its cost stage, posing one decision whose only option is the source), and
//! commit. A hand ability is never a mana ability (the compile refuses one).
//!
//! The cycled flag: an ability row's `zone` is `1` for a hand ability and has
//! bit `0x80` set for cycling (`gx_compile::cycling::{HAND, CYCLING}`), so a
//! frame's `Ability.zone & 0x80 != 0` says the discard it pays is a cycling
//! (CR 702.29c): the cost stage (`activate/costs.rs`) marks the discard it
//! emits with `gx_state::event::emit::CYCLED`.
//!
//! Abilities that work from a graveyard (CR 113.6b; unearth, 702.84a) ride
//! the same mask with row `zone` 2 ([`zone_of`]): when
//! `Program::has_graveyard_abilities`, the walk adds `seat`'s own graveyard
//! to the hand's slots (a graveyard is its owner's, CR 404.1), so the codes
//! stay in slot order, and the ability's own timing holds (CR 602.5d).
//!
//! A card in a graveyard or in a hand has the activated abilities a static grants it too
//! (CR 113.6, 613.1f, 602.2): past its printed ones (`act_sets::ability_at`,
//! index `own + j`), the walk lists each granted one whose row `zone` is that
//! zone's ([`walk_granted`]). Such a row is marked [`GRANTED`], so the
//! card whose static grants it gets no graveyard ability of its own from it.
//!
//! Cost: a program with none pays one bool. With some, one walk over the
//! seat's hand segment per priority listing (seven cards typically), one
//! mask read per card, and `ready_in` only for a card whose mask is set.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#activation-sets); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::derive::{Buffer, Program, ViewId};

use super::{Afford, operand, try_ready_in};

/// `Ability.zone` bit of a granted row (`gx_compile::cycling::GRANTED`, CR
/// 613.1f): the row's zone holds for the object it was granted to.
const GRANTED: u8 = 1 << 4;

/// `Ability.zone` bit for reinforce (`gx_compile::cycling::REINFORCE`,
/// CR 702.77b): the ability exists in every zone, not a cycling discard.
const REINFORCE: u8 = 1 << 6;

/// `Ability.zone` bit for cycling (`gx_compile::cycling::CYCLING`): the
/// discard the ability's cost pays is a cycling (CR 702.29c).
pub(in crate::control) const CYCLING: u8 = 1 << 7;

/// `Ability.zone` of an ability its owner's graveyard works
/// (`gx_compile::cycling::GRAVEYARD`, CR 702.84a).
const GRAVEYARD: u8 = 2;

/// `Ability.zone` of an ability a hand works (`gx_compile::cycling::HAND`,
/// CR 113.6j: its cost can be paid only there).
const HAND: u8 = 1;

/// `Ability.zone` bit that adds the command zone to a hand ability
/// (`gx_compile::cycling::COMMAND`, CR 702.49d): the commander its owner has
/// there works it too. Alone it is an emblem's (CR 114.4).
pub(super) const COMMAND: u8 = 1 << 3;

/// `Ability.zone` of an ability that works while its card is exiled
/// (`gx_compile::cycling::EXILED`, CR 113.6b).
const EXILED: u8 = 1 << 2;

/// The `Ability.zone` an ability of a card in `zone` must have to work
/// there: 1 in a hand, 2 in a graveyard (index 2 mod 3 below the
/// battlefield's), [`COMMAND`] in the command zone, else 0, the
/// battlefield's (CR 113.6, 113.6b).
pub(super) fn zone_of(zone: u8, bf: u8) -> u8 {
    if zone < bf && !zone.is_multiple_of(3) {
        zone % 3
    } else if zone == bf + 3 {
        COMMAND
    } else if zone == bf + 2 {
        EXILED
    } else {
        0
    }
}

/// Whether an ability whose row zone is `ab_zone` works from a card in
/// `zone` (CR 113.6b: an ability that says where it works works only there).
pub(super) fn zone_ok(ab_zone: u8, zone: u8, bf: u8) -> bool {
    let want = ab_zone & !(CYCLING | REINFORCE | GRANTED);
    if want & !COMMAND == HAND && gx_state::mutant::on("hand-ability-battlefield-only") {
        return zone_of(zone, bf) == 0;
    }
    // CR 702.49d: a hand ability that also names the command zone.
    let at = zone_of(zone, bf);
    if want & COMMAND != 0 && !gx_state::mutant::on("command-ability-hand-only") {
        // CR 113.6b, 903.6: an ability of the command zone alone works nowhere else.
        if want == COMMAND && !gx_state::mutant::on("command-ability-on-battlefield") {
            return at == COMMAND;
        }
        return at == COMMAND || at == want & !COMMAND;
    }
    want & !COMMAND == at
        || (want == GRAVEYARD && gx_state::mutant::on("graveyard-ability-anywhere"))
}
/// Whether the program has abilities a hand or a graveyard works, printed or
/// granted: `Program::has_hand_abilities` ("some face has a hand or graveyard
/// ability"), so every listing gate is one program read, as before granted rows.
pub(crate) fn any(prog: &dyn gx_view::derive::Program) -> bool {
    prog.has_hand_abilities()
}

use crate::control::cast::SlotWalk;
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::{Held, Sink, class, code};

/// Whether `seat` may activate the abilities that `s`, in the command zone, has there: its own
/// commander's (CR 702.49d), never a token's or a copy's, and its own emblem's (CR 114.2, 114.4).
fn works_in_command(prog: &dyn Program, s: &Slot, seat: u8, n: usize) -> bool {
    use gx_state::event::emit::commander as cmdr;
    use gx_state::zone::status;
    // Engine point (CR 114.4): wrong, an emblem's activated ability is offered to its owner's
    // opponents.
    let theirs = gx_state::mutant::on("emblem-ability-for-opponents");
    if gx_view::emblem::is_emblem(s, prog, n) {
        return (s.owner() == seat) != theirs;
    }
    s.owner() == seat
        && cmdr::index_of(s.cmdr).is_some()
        && s.status & (status::TOKEN | status::COPY) == 0
}

/// Whether `s` is a face-up card of `seat` in exile, in a program where abilities work from there: its owner
/// activates them (CR 108.4a, 406.3, 602.2).
fn exiled(prog: &dyn Program, s: &Slot, seat: u8, n: usize) -> bool {
    // Engine point `exiled-ability-for-anyone` (CR 602.2): wrong, every player may activate it.
    let owned = s.owner() == seat || gx_state::mutant::on("exiled-ability-for-anyone");
    s.zone == zone::exile(n)
        && prog.has_exile_abilities()
        && owned
        && s.status & zone::status::FACE_DOWN == 0
}

/// The printed card and face of the card in `slot` when it is in `seat`'s
/// hand (or graveyard, for a program with graveyard abilities) and the
/// program gives it hand abilities (a bit per index), else `None`.
fn printed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Option<(u16, u8, u8)> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied()?;
    // CR 113.6b, 702.84a: an ability that works from a graveyard works from
    // its owner's, and a graveyard is its owner's (CR 404.1).
    let n = cx.g.regions().n;
    let in_command = s.zone == zone::command(n) && works_in_command(prog, &s, seat, n);
    let there = exiled(prog, &s, seat, n);
    let seat = usize::from(seat);
    if s.zone != zone::hand(seat)
        && !in_command
        && !there
        && !(s.zone == zone::graveyard(seat) && prog.has_graveyard_abilities())
    {
        return None;
    }
    let mask = prog.hand_abilities(s.card, s.face);
    (mask != 0).then_some((s.card, s.face, mask))
}

/// Fills `held` with `seat`'s hand codes (the same as [`try_list`]), reusing
/// caller-owned `af`; `Ok(false)` when they do not fit, and nothing is held.
pub(super) fn try_collect_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    held: &mut Held,
    af: &mut Afford,
) -> Result<bool, StepError> {
    let mut err = None;
    let fit = held.fill(|s| {
        if let Err(e) = walk_hand(cx, seat, s, af) {
            err = Some(e);
        }
    });
    if let Some(e) = err {
        return Err(e);
    }
    Ok(fit)
}

/// Appends `seat`'s activations from its hand, as `class::ACTIVATE` codes in
/// slot, then index, order (CR 602.2, 702.29a). A program with none costs
/// the one program read.
#[inline(always)]
pub(super) fn try_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if any(cx.env.derive.prog) {
        let mut af = Afford::new();
        walk_hand(cx, seat, sink, &mut af)?;
    }
    Ok(())
}

/// Engine point (CR 702.29a): cycling is offered only with an empty stack, as
/// if it had sorcery timing. Debug builds only.
#[cold]
fn cycling_empty_stack_point() -> bool {
    gx_state::mutant::on("cycling-needs-empty-stack")
}

/// The place of ability `i` ([`try_ready_in`]): with none the payment judge is not asked where the
/// walk does not pay (CR 602.2b, 601.2g).
fn place(i: u8) -> u8 {
    // Engine point (wrong): the walk alone says what cycling can be paid with.
    if gx_state::mutant::on("hand-ability-judge-unasked") {
        return 0;
    }
    i.saturating_add(1)
}

/// Puts the cards of the hand `own` that a static gives an ability into `walk` (CR 113.10, 702.29a), and says
/// whether there are any. `chars` is pulled.
fn given_to_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    own: u8,
    walk: &mut SlotWalk,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    // Engine point: wrong, what a card was given isn't offered.
    if gx_state::mutant::on("given-hand-ability-not-offered") {
        return Ok(false);
    }
    let r = cx.g.regions();
    let chars = cx.d.view().chars;
    let mut any = false;
    for &si in zone::segment(r.order, r.zones, r.index, own) {
        if gx_view::chars::grants_at(chars, usize::from(si)).1 != 0 {
            any = true;
            walk.insert(si);
        }
    }
    Ok(any)
}

/// Puts the exiled cards that `seat` may work ([`exiled`]) into `walk`, and says whether one was given an
/// ability. Pulls `chars`.
fn own_exiled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
    let r = cx.g.regions();
    let chars = cx.d.view().chars;
    let mut any = false;
    for &si in zone::segment(r.order, r.zones, r.index, zone::exile(r.n)) {
        let s = r.slots.get(usize::from(si));
        if s.is_some_and(|s| exiled(prog, s, seat, r.n)) {
            any |= gx_view::chars::grants_at(chars, usize::from(si)).1 != 0;
            walk.insert(si);
        }
    }
    Ok(any)
}

/// Pre-filters `seat`'s hand, commanders and emblems in command zone, and graveyard
/// (when `yard`), inserting only slots that carry a hand/graveyard/command
/// ability or a granted one that works there. Returns `(walk, chars_pulled,
/// has_granted)`.
fn collect_candidates<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    yard: bool,
) -> Result<(SlotWalk, bool, bool), StepError> {
    let prog = cx.env.derive.prog;
    let mut walk = SlotWalk::empty();
    let mut has_granted = false;
    let own_hand = zone::hand(usize::from(seat));
    let given = prog.gives_hand_abilities() && {
        has_granted = given_to_hand(cx, own_hand, &mut walk)?;
        true
    };
    let yard_nonempty = {
        let r = cx.g.regions();
        for &si in zone::segment(r.order, r.zones, r.index, own_hand) {
            if r.slots
                .get(usize::from(si))
                .is_some_and(|s| prog.hand_abilities(s.card, s.face) != 0)
            {
                walk.insert(si);
            }
        }
        // CR 702.49d, 114.4: the seat's own commanders and emblems.
        for &si in zone::segment(r.order, r.zones, r.index, zone::command(r.n)) {
            if r.slots.get(usize::from(si)).is_some_and(|s| {
                prog.hand_abilities(s.card, s.face) != 0 && works_in_command(prog, s, seat, r.n)
            }) {
                walk.insert(si);
            }
        }
        yard && !zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard(usize::from(seat)),
        )
        .is_empty()
    };
    if yard_nonempty {
        cx.pull(ViewId::Chars)?;
        let r = cx.g.regions();
        let chars = cx.d.view().chars;
        for &si in zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard(usize::from(seat)),
        ) {
            let printed = r
                .slots
                .get(usize::from(si))
                .is_some_and(|s| prog.hand_abilities(s.card, s.face) != 0);
            let granted = gx_view::chars::grants_at(chars, usize::from(si)).1 != 0;
            if granted {
                has_granted = true;
            }
            if printed || granted {
                walk.insert(si);
            }
        }
    }
    let exile = prog.has_exile_abilities();
    if exile {
        has_granted |= own_exiled(cx, seat, &mut walk)?;
    }
    Ok((walk, yard_nonempty || given || exile, has_granted))
}

/// [`try_list`] for a program that has hand abilities.
#[inline(never)]
fn walk_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let yard = prog.has_graveyard_abilities();
    let (mut walk, chars_pulled, has_granted) = collect_candidates(cx, seat, yard)?;
    if walk.is_empty() {
        return Ok(());
    }
    if !chars_pulled {
        cx.pull(ViewId::Chars)?;
    }
    let stack_busy = {
        let r = cx.g.regions();
        !zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
    };
    while let Some(slot) = walk.pop() {
        if let Some((card, face, mut want)) = printed(cx, seat, slot) {
            while want != 0 {
                let i = want.trailing_zeros() as u8;
                want &= want - 1;
                let Some(ab) = prog.ability(card, face, i) else {
                    break;
                };
                if ab.zone != 0
                    && !(ab.zone & CYCLING != 0 && stack_busy && cycling_empty_stack_point())
                    && try_ready_in(cx, seat, slot, &ab, false, af, place(i))?
                    && !sink.push(code(class::ACTIVATE, operand(slot, i)))
                {
                    return Ok(());
                }
            }
        }
        if has_granted && !walk_granted(cx, seat, slot, sink, af)? {
            return Ok(());
        }
    }
    Ok(())
}

/// The face and printed ability count of the card in `slot` when it is in
/// `seat`'s graveyard or hand and a static grants it an ability (CR 113.6, 613.1f).
/// `chars` is pulled.
fn granted_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Option<(Option<(u16, u8)>, u8)> {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(slot)).copied()?;
    // The zone first: a card with no such grant costs two compares.
    let who = usize::from(seat);
    let there = s.zone == zone::graveyard(who) && prog.has_graveyard_abilities()
        || s.zone == zone::hand(who) && prog.gives_hand_abilities()
        || exiled(prog, &s, seat, cx.g.regions().n);
    if !there || gx_view::chars::grants_at(cx.d.view().chars, usize::from(slot)).1 == 0 {
        return None;
    }
    let face = super::plain::face_of(cx.g, &*cx.d, prog, slot);
    let own = face.map_or(0, |(card, f)| gx_view::act_sets::own_count(prog, card, f));
    Some((face, own))
}

/// Appends the abilities granted to the card in `slot`, in `seat`'s
/// graveyard or hand, that work from there and are ready now (CR 113.6, 602.2,
/// 613.1f), as `class::ACTIVATE` codes in index order; `Ok(false)` when
/// `sink` is full.
fn walk_granted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<bool, StepError> {
    let Some((face, own)) = granted_at(cx, seat, slot) else {
        return Ok(true);
    };
    let prog = cx.env.derive.prog;
    for i in own..gx_view::act_sets::MAX_SLOT_ABILITIES {
        let Some(ab) = gx_view::act_sets::ability_at(prog, &cx.d.view(), face, slot.into(), i)
        else {
            break;
        };
        if ab.zone != 0
            && try_ready_in(cx, seat, slot, &ab, false, af, i.saturating_add(1))?
            && !sink.push(code(class::ACTIVATE, operand(slot, i)))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `seat` may activate an ability of the card in `slot`, which is
/// in a hand: it is `seat`'s own hand (CR 113.6b: a card's abilities from a
/// hand are its controller's, and a card in a hand is its owner's) and the
/// program names a hand ability for the card. Which ability is the caller's
/// index; [`try_list`] offers only the named ones. `chars` is pulled.
pub(super) fn try_may_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    if !any(cx.env.derive.prog) {
        return Ok(false);
    }
    cx.pull(ViewId::Chars)?;
    Ok(printed(cx, seat, slot).is_some() || granted_at(cx, seat, slot).is_some())
}

/// CR 702.49b: the card whose hand ability is announced (it stays in the hand
/// while the ability is on the stack, unless the cost discards it) is
/// revealed to every player from then on. Nothing for an ability that is not
/// a hand ability, or whose cost discards its source.
pub(super) fn reveal_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: gx_state::store::ObjRef,
    ab: &gx_prog::spell::Ability<'_>,
) -> Result<(), StepError> {
    use gx_prog::spell::leg;
    if ab.zone == 0
        || ab.zone & (CYCLING | REINFORCE) != 0
        || ab.costs.iter().any(|l| l.kind == leg::DISCARD)
        || gx_state::mutant::on("ninjutsu-source-unrevealed")
    {
        return Ok(());
    }
    let r = cx.g.regions();
    let n = r.n;
    let in_hand = gx_state::store::resolve(r.slots, src)
        .and_then(|si| r.slots.get(si as usize))
        .is_some_and(|s| s.zone == zone::hand(usize::from(s.owner())));
    if !in_hand {
        return Ok(());
    }
    let b = cx.batch()?;
    let ev = gx_state::event::Event::new(gx_state::event::EventKind::Reveal, b)
        .with_a(src.to_u32())
        .with_b((1u32 << n) - 1);
    cx.emit_with(&ev, &[]).map(|_| ())
}

/// The row that hides the card the ability `leaving` showed from its announcement, as the ability leaves the stack in any
/// way (CR 702.49b), while the card is still in its owner's hand: from every seat but the owner. A card that moved is
/// another object (CR 400.7), so nothing is hidden for it. Another activated ability of the card shows it on
/// (CR 701.20a), unless the rows `staged` take that one off the stack too. A copy was never activated, so it shows
/// nothing and hides nothing (CR 602.2a, 707.10).
pub(in crate::control) fn conceal<G: gx_state::event::EmitStore>(
    g: &mut G,
    leaving: gx_state::store::ObjRef,
    staged: &[gx_state::event::Event],
) -> Option<gx_state::event::Event> {
    use gx_state::event::{Event, EventKind};
    use gx_state::store::{ObjRef, resolve};
    if gx_state::mutant::on("ninjutsu-reveal-persists") {
        return None;
    }
    let r = g.regions();
    let all = (1u32 << r.n) - 1;
    // Engine point (CR 707.10, 701.20a): wrong, a copy of the ability shows the card on.
    let copies = gx_state::mutant::on("copied-ability-shows-the-card");
    let copy = |status: u16| status & gx_state::zone::status::COPY != 0 && !copies;
    let own = r.slots.get(usize::from(resolve(r.slots, leaving)?))?;
    if own.stack_source == 0 || copy(own.status) {
        return None;
    }
    let src = own.stack_source;
    let s = r
        .slots
        .get(usize::from(resolve(r.slots, ObjRef::from_u32(src))?))?;
    let others = all & !(1u32 << s.owner());
    if s.zone != zone::hand(usize::from(s.owner())) || u32::from(s.known) & others == 0 {
        return None;
    }
    let pops =
        |o: u32| (staged.iter()).any(|e| e.event_kind() == Some(EventKind::PopStack) && e.a == o);
    let shows = |&i: &u16| {
        r.slots.get(usize::from(i)).is_some_and(|a| {
            let o = ObjRef {
                slot: i,
                incarnation: a.incarnation,
            };
            a.stack_source == src
                && a.cast_flags & gx_state::event::push_ability::ACTIVATED != 0
                && !copy(a.status)
                && o != leaving
                && !pops(o.to_u32())
        })
    };
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    // Engine point (CR 602.2a, 701.20a): wrong, the first ability to leave hides the card.
    let on = !gx_state::mutant::on("first-ability-hides-the-card") && stack.iter().any(shows);
    let hide = Event::new(EventKind::Conceal, 0).with_a(src);
    (!on).then_some(hide.with_b(others))
}
