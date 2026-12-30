//! `gx-core::control::resolve::finish`: the end of a resolution (CR 608.2n, 608.3).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).
//!
//! `finish` releases the targets run and moves the spell (or pops the
//! ability); `destination` picks where a resolved spell goes. Moved out of
//! `resolve.rs` unchanged.

use gx_state::event::emit::enter_face;
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{DEAD, FLAGS, battle, bestow, done, flag, mark, mutate};
use crate::act::entering::aura;
use crate::control::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError, cast};

/// 608.2n: releases the targets run, moves a spell to its owner's
/// graveyard (an ability leaves by `PopStack`) through `act` (D4, F8), pops
/// the frame and gives the active player priority (117.3b). A leave that
/// waits on a replacement choice sets [`flag::LEAVING`] and keeps the frame.
/// `removed`: the object did not resolve (608.2b, 603.4), so a permanent
/// spell goes to the graveyard too, never to [`destination`].
pub(super) fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    n: usize,
    removed: bool,
) -> Result<Flow, StepError> {
    if crate::control::replace::is_routine(cx, f) {
        crate::control::replace::ended(cx, o)?;
        return done(cx);
    }
    let (si, s) = {
        let r = cx.g.regions();
        let si = gx_state::store::resolve(r.slots, o).map(usize::from);
        (si, si.and_then(|si| r.slots.get(si)).copied())
    };
    let has_run = s.is_some_and(|s| s.targets_at != 0);
    let ability = s.is_some_and(|s| s.stack_source != 0);
    let owner = s.map_or(0, |s| s.owner());
    // CR 608.2m, 800.4a: the spell of a player who has left goes as their objects did.
    if let Some(ev) = crate::control::leave::held_move(&cx.g.regions_ref(), o) {
        crate::control::step::stage(cx, 0, ev)?;
        return match crate::control::step::propose(cx, f.at, 1)? {
            crate::control::step::Proposed::Suspended => mark(cx, f, flag::LEAVING),
            crate::control::step::Proposed::Done(_) => done(cx),
        };
    }
    // CR 702.140c: a mutating creature spell does not enter, it merges with its target.
    if let Some(si) = si.filter(|_| s.is_some_and(|s| s.face == 1) && !ability && !removed)
        && let Some(flow) = mutate::merge(cx, f, (si, o))?
    {
        return Ok(flow);
    }
    let live = si.is_some();
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    let dead = cx.read(f.at as usize + DEAD, 1) as u8;
    let (mut dest, host, is_battle) = match si.filter(|_| !ability && !removed) {
        Some(si) => destination(cx, si, owner, n, dead)?,
        None => (removed_zone(cx, (removed, ability), owner), None, false),
    };
    let protector = match (
        si,
        is_battle && dest == zone::battlefield(cx.layout_seats()),
    ) {
        (Some(si), true) => match battle::choose(cx, f, si, fl)? {
            battle::Choice::Ask(seat) => {
                return Ok(Flow::Decide(Ask {
                    seat,
                    answerer: seat,
                    kind: DecisionKind::Choose,
                }));
            }
            battle::Choice::Set(p) => Some(p),
            battle::Choice::None => None,
        },
        _ => None,
    };
    // Only an Omen's resolution (CR 721.3d) goes to a library.
    let shuffled = dest == zone::library(owner as usize);
    // CR 608.2n: the way a spell was cast may send it elsewhere than its
    // owner's graveyard (the casting family's).
    if live && !ability && dest == zone::graveyard(owner as usize) {
        dest = cast::origin::leave_to(cx, o).unwrap_or(dest);
    }
    // CR 608.3c: the Aura's target, read before the targets run is released.
    let host = host.map(|()| aura_host(cast::targets_of(cx.g, o, 1)[0]));
    if live && has_run && n > 0 {
        let b = cx.batch()?;
        let c = stack_word::c(stack_word::TARGETS, 0, n as u8) | stack_word::RELEASE;
        let ev = Event::new(K::StackWord, b).with_a(o.to_u32()).with_c(c);
        cx.emit_with(&ev, &[])?;
    }
    let mut sneaks = None;
    if live {
        let ev = if ability {
            Event::new(K::PopStack, 0)
                .with_a(o.to_u32())
                .with_cause(Cause::Resolve as u8)
        } else {
            let pos = if dest == zone::graveyard(owner as usize) || shuffled {
                Pos::Top
            } else {
                Pos::Bottom
            };
            let zm = resolve_move(o, dest, pos, removed);
            if dest == zone::battlefield(cx.layout_seats()) {
                let (zm, t) = entering(cx, (si, o), zm);
                sneaks = t;
                zm
            } else {
                zm
            }
        };
        crate::control::step::stage(cx, 0, ev)?;
        let mut staged = beside(cx, (si, o), (ability, removed), (host, protector), dest)?;
        if shuffled {
            staged += shuffled_in(cx, staged, owner, o)?;
        }
        staged += joining(cx, staged, sneaks)?;
        let out = crate::control::step::propose(cx, f.at, staged)?;
        if out == crate::control::step::Proposed::Suspended {
            wait(cx, f, sneaks)?;
            return mark(cx, f, flag::LEAVING);
        }
        if let Some(t) = sneaks {
            cast::origin::rider::attacks(cx, f.at, o, t)?;
        }
    }
    done(cx)
}

/// Stages the row that has the entering creature attack as it enters (CR 702.190b, 508.4), when `sneaks` says
/// whom; gives the count staged.
fn joining<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    staged: usize,
    sneaks: Option<u32>,
) -> Result<usize, StepError> {
    let Some(target) = sneaks.and_then(|t| t.checked_sub(1)) else {
        return Ok(0);
    };
    crate::control::step::stage(cx, staged, crate::act::joins::marker(target))?;
    Ok(1)
}

/// Stages the shuffle of the library of `owner` that `o` joined, the row after the move (CR 721.3d); gives
/// the count staged.
fn shuffled_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    staged: usize,
    owner: u8,
    o: ObjRef,
) -> Result<usize, StepError> {
    if gx_state::mutant::on("omen-no-shuffle") {
        return Ok(0);
    }
    let marker = crate::act::shuffle::marker(0, owner, o.to_u32());
    crate::control::step::stage(cx, staged, marker)?;
    Ok(1)
}

/// Stages the rows that go with the leaving move, which is row 0; gives the count staged.
fn beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    (ability, removed): (bool, bool),
    (host, protector): (Option<u32>, Option<u8>),
    dest: u8,
) -> Result<usize, StepError> {
    let mut staged = 1 + hide_shown(cx, si, ability, 1)?;
    if let Some(h) = host {
        crate::control::step::stage(cx, staged, bestow::entering_attach(o, h))?;
        staged += 1;
    }
    if let Some(p) = protector {
        crate::control::step::stage(cx, staged, battle::entering_protector(o, p))?;
        staged += 1;
    }
    if let Some(ev) = cast::origin::rider::entering(cx, (si, o), dest)? {
        crate::control::step::stage(cx, staged, ev)?;
        staged += 1;
    }
    if !ability && !removed {
        cast::cost_link::carry_all(cx, o, dest, &mut staged)?;
    }
    Ok(staged)
}

/// The move of a permanent spell onto the battlefield, and what it will attack if it was
/// cast for its sneak cost, which also has it enter tapped (CR 702.190b).
fn entering<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, o): (Option<usize>, ObjRef),
    zm: Event,
) -> (Event, Option<u32>) {
    let sneaks = cast::origin::rider::sneaks(cx, o);
    let tapped = u32::from(sneaks.is_some()) * enter_face::TAPPED;
    (zm.with_b(entry_b(cx, si, zm.b) | tapped), sneaks)
}

/// Keeps in frame `f` what its waiting permanent will attack.
fn wait<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sneaks: Option<u32>,
) -> Result<(), StepError> {
    if let Some(t) = sneaks {
        cx.set(f.at as usize + super::AUX, 4, u64::from(t))?;
        cx.set(f.at as usize + super::ITER, 2, SNEAKS)?;
    }
    Ok(())
}

/// The frame's `iter` while its spell, cast for its sneak cost, waits to enter (CR 702.190b):
/// `aux` holds what the permanent will attack. No routine emits as many batches.
const SNEAKS: u64 = 0xFFFF;

/// The spell of frame `f` left the stack after a replacement choice (F8).
pub(super) fn left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    if cx.read(at + super::ITER, 2) == SNEAKS {
        let o = ObjRef::from_u32(cx.read(at + super::OBJ, 4) as u32);
        let t = cx.read(at + super::AUX, 4) as u32;
        cast::origin::rider::attacks(cx, f.at, o, t)?;
    }
    done(cx)
}

/// The `attached` word an Aura spell's first target `t` makes (CR 608.3c): an
/// Aura that enchants a player has a seat for its target (CR 303.4a, 702.5d)
/// and attaches to that player (CR 701.3a); any other target is an object.
fn aura_host(t: u32) -> u32 {
    if t < crate::exec::SEAT_LIMIT {
        gx_state::event::emit::player_host(t as u8).to_u32()
    } else {
        t
    }
}

/// The `ZoneMove` of spell `o` leaving the stack for `dest` (CR 608.2n). CR
/// 608.2b: a spell removed without resolving says so in `b`, which a rebound
/// spell's replacement entry reads (`qual::RESOLVED`).
fn resolve_move(o: ObjRef, dest: u8, pos: Pos, removed: bool) -> Event {
    Event::zone_move(0, o.to_u32(), pack_dest(dest, pos), Cause::Resolve).with_b(u32::from(removed))
}

/// Where a resolved spell goes (CR 608.2n, 608.3): a permanent spell (one
/// with a permanent card type, CR 110.4) onto the battlefield, every other
/// spell to its owner's graveyard. The move is an ordinary `ZoneMove`
/// through `act`, so enters-the-battlefield replacements and triggers see
/// it and the fold stamps summoning sickness (302.6).
///
/// An Aura spell (an enchantment whose face is an Aura with a target,
/// 303.4a) enters attached to its target (608.3c: `Some(())` asks the
/// caller to attach it); with its target illegal (`dead` bit 0), or one it
/// can't enchant ([`host_takes`], 303.4i), it goes to its owner's graveyard
/// instead (608.3b, 608.3e). A permanent spell whose
/// controller is not its owner enters under its controller's control: the
/// `ZoneMove` fold keeps a resolving spell's controller (110.2a, 608.3).
fn destination<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    owner: u8,
    targets: usize,
    dead: u8,
) -> Result<(u8, Option<()>, bool), StepError> {
    use gx_view::derive::Buffer;
    use gx_view::sba_cand::ty::{BATTLE, PERMANENT};
    // CR 716.3d: an Adventure resolves into exile, not the graveyard.
    let inset = cx.g.regions().slots.get(si).map(|s| s.cast_as);
    if inset == Some(gx_state::event::emit::cast_as::INSET) {
        // CR 721.3d: an Omen resolves into its owner's library (shuffled by
        // `finish`), never exile; only an Adventure goes there.
        let card = cx.g.regions().slots.get(si).map_or(0, |s| s.card);
        let omen = cx.env.derive.prog.layout(card) == gx_view::ce::part::layout::OMEN;
        if omen && !gx_state::mutant::on("omen-to-exile") {
            return Ok((zone::library(owner as usize), None, false));
        }
        return Ok((zone::exile(cx.layout_seats()), None, false));
    }
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let t = gx_view::chars::get(&cx.d.view(), si).map_or(0, |e| gx_view::chars::types(&e));
    let gy = zone::graveyard(owner as usize);
    if t & PERMANENT == 0 || spell_dies(t) {
        return Ok((gy, None, false));
    }
    let is_battle = t & BATTLE != 0;
    let (card, face) =
        cx.g.regions()
            .slots
            .get(si)
            .map_or((0, 0), |s| (s.card, s.face));
    // Enchantment (02-signature bit 5) with a target and an Aura face.
    let aura = t & (1 << 5) != 0
        && targets > 0
        && cx.env.derive.prog.face(card, face).attach == gx_view::ce::part::attach::AURA;
    if !aura {
        return Ok((zone::battlefield(cx.layout_seats()), None, is_battle));
    }
    if dead & 1 != 0 || !host_takes(cx, si) {
        return Ok((gy, None, false));
    }
    Ok((zone::battlefield(cx.layout_seats()), Some(()), is_battle))
}

/// Whether the permanent the Aura spell in slot `si` targets may be enchanted by it, asked before it
/// enters and under the spell's controller (CR 303.4i, 614.17d): the test an Aura put onto the
/// battlefield asks ([`aura::fits`]). A legal target may be something no other Aura can enchant. `chars`
/// is current. A player is no host with such a rule. Engine point `aura-spell-host-unasked`: wrong, the
/// target always takes it.
fn host_takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    use gx_view::derive::Buffer;
    let Some(s) = cx.g.regions().slots.get(si).copied() else {
        return true;
    };
    let o = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    let host = cast::targets_of(cx.g, o, 1)[0];
    let r = cx.g.regions();
    let patches = &*r.patches;
    let v = cx.d.view();
    let (Some(h), Some(mut e)) = (
        gx_state::store::resolve(r.slots, ObjRef::from_u32(host)),
        gx_view::chars::get(&v, si),
    ) else {
        return true;
    };
    e.set_controller(s.controller());
    aura::fits(
        &r,
        (&v, patches),
        cx.env.derive.prog,
        (si, &e),
        usize::from(h),
    ) || gx_state::mutant::on("aura-spell-host-unasked")
}

/// Where a spell removed without resolving goes: its owner's graveyard
/// (CR 608.3b). Engine point `removed-spell-exiled`: wrong, exile.
#[cold]
fn removed_zone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (removed, ability): (bool, bool),
    owner: u8,
) -> u8 {
    if removed && !ability && gx_state::mutant::on("removed-spell-exiled") {
        return zone::exile(cx.layout_seats());
    }
    zone::graveyard(owner as usize)
}

/// Engine point `enchantment-spell-to-graveyard` (CR 303.2): wrong, a
/// resolving enchantment spell that is no creature goes to the graveyard.
#[inline(always)]
fn enchantment_spell_dies(t: u16) -> bool {
    use gx_view::sba_cand::ty::{CREATURE, ENCHANTMENT};
    gx_state::mutant::on("enchantment-spell-to-graveyard")
        && t & ENCHANTMENT != 0
        && t & CREATURE == 0
}

/// The `b` word of a resolving permanent spell's move onto the battlefield,
/// from its move's `b`: a spell cast transformed enters transformed (CR
/// 712.8a). Engine points: wrong, it enters front face up
/// (`transformed-spell-enters-front`), and every one enters tapped
/// (`permanent-enters-tapped`, CR 110.5b).
fn entry_b<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: Option<usize>,
    b: u32,
) -> u32 {
    use gx_state::event::emit::enter_face::{TAPPED, TRANSFORMED};
    let mut b = b;
    if let Some(s) = si.and_then(|i| cx.g.regions().slots.get(i))
        && s.cast_as == gx_state::event::emit::cast_as::TRANSFORMED
    {
        let front = gx_state::mutant::on("transformed-spell-enters-front");
        b = if front { 0 } else { u32::from(s.face) } | TRANSFORMED;
    }
    if gx_state::mutant::on("permanent-enters-tapped") {
        b |= TAPPED;
    }
    b
}

/// The engine points that send a resolving permanent spell of type set `t`
/// to its owner's graveyard: `permanent-spell-lost` (CR 110.4, 110.4b,
/// 608.3: wrong, every one) and the three below.
#[inline(always)]
fn spell_dies(t: u16) -> bool {
    gx_state::mutant::on("permanent-spell-lost")
        || enchantment_spell_dies(t)
        || battle_spell_dies(t)
        || artifact_spell_dies(t)
}

/// Engine point `artifact-spell-to-graveyard` (CR 301.2): wrong, a resolving
/// artifact spell that is no creature goes to the graveyard.
#[inline(always)]
fn artifact_spell_dies(t: u16) -> bool {
    // Artifact is 02-signature bit 0.
    gx_state::mutant::on("artifact-spell-to-graveyard")
        && t & 1 != 0
        && t & gx_view::sba_cand::ty::CREATURE == 0
}

/// Engine point `battle-spell-to-graveyard` (CR 310.2): wrong, a resolving
/// battle spell goes to the graveyard.
#[inline(always)]
fn battle_spell_dies(t: u16) -> bool {
    gx_state::mutant::on("battle-spell-to-graveyard") && t & gx_view::sba_cand::ty::BATTLE != 0
}

/// CR 702.49b: stages the hiding of the card an ability showed from its
/// announcement, as the ability (the stack object in slot `si`) leaves the
/// stack, when the card is still in its owner's hand, as row `at`; the rows
/// staged (0 or 1).
fn hide_shown<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: Option<usize>,
    ability: bool,
    at: usize,
) -> Result<usize, StepError> {
    let shown = si.filter(|_| ability).and_then(|i| {
        let s = cx.g.regions().slots.get(i)?;
        Some(ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        })
    });
    let Some(hide) = shown.and_then(|own| crate::control::activate::hand_conceal(cx.g, own, &[]))
    else {
        return Ok(0);
    };
    crate::control::step::stage(cx, at, hide)?;
    Ok(1)
}
