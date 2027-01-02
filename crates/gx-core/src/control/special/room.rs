//! `gx-core::control::special::room`: the special action that unlocks a Room's
//! door (CR 116.2m, 709.5e). Its controller, with priority in a main phase of
//! their own turn and the stack empty, pays the mana cost of a locked half;
//! no stack object is made (CR 116.3).
//!
//! The listing offers `code(SPECIAL, operand(slot, UNLOCK_LEFT | UNLOCK_RIGHT))`
//! for each such half, merged into `special::suspend::list`. [`act`] pushes the
//! cost-only `Activate` frame plot uses, with a key per door: its ability pays
//! the cost, then runs `SET_FACE ctx.source, UNLOCK, door` at `COMMIT`.
//!
//! Cost: a program with no Room never reaches this module (one flag test).

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::emit::face_change;
use gx_state::facts::{self, DOOR_0, DOOR_1};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::{Buffer, ViewId};

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{Afford, affordable, land};
use crate::control::step::id::{MAIN1, MAIN2};
use crate::legal::{class, code};

/// Synthetic cost-ability keys of the two doors, from the engine mark registry.
pub use crate::marks::routine::COST_KEY_DOOR;

const REG: u8 = Mode::Reg as u8;
const IMM: u8 = Mode::Imm as u8;

/// `LOAD r0, ctx.source; SET_FACE r0, #UNLOCK, #door; RET` for `door`.
const fn routine(door: u16) -> [Op; 3] {
    [
        Op::new(
            Opcode::Load,
            REG | (Mode::Ctx as u8) << 2,
            0,
            OpCtx::Source as u16,
            0,
        ),
        Op::new(
            Opcode::SetFace,
            REG | IMM << 2 | IMM << 4,
            0,
            face_change::UNLOCK as u16,
            door,
        ),
        Op::new(Opcode::Ret, 0, 0, 0, 0),
    ]
}

static ROUTINES: [[Op; 3]; 2] = [routine(0), routine(1)];

/// The door (0 left, 1 right) a special-action kind names.
const fn door_of(kind: u32) -> u8 {
    (kind - land::action::UNLOCK_LEFT) as u8
}

/// The synthetic cost ability that unlocks door `door` of the Room `card`:
/// the half's mana cost, then the routine.
fn ability_of(prog: &dyn gx_view::derive::Program, card: u16, door: u8) -> Option<Ability<'_>> {
    let half = prog.spell(card, door + 1)?;
    Some(Ability {
        any_player: false,
        // Engine point (CR 709.5e): the unlock pays nothing.
        cost: if gx_state::mutant::on("unlock-cost-unpaid") {
            [0; 8]
        } else {
            half.cost
        },
        tap: false,
        mana: false,
        effect: Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            ops: ROUTINES.get(usize::from(door))?,
            consts: &[],
            regs: 1,
            timing: Timing::Instant,
            routine: COST_KEY_DOOR.0 + u16::from(door),
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        },
        costs: &[],
        identity: 0,
        zone: 0,
    })
}

/// The synthetic cost ability of the unlock `Activate` frame `f` of key `key`.
pub(in crate::control) fn cost_ability<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
    key: u16,
) -> Option<Ability<'p>> {
    let src = super::frame_source(cx, f);
    let si = gx_state::store::resolve(cx.g.regions().slots, src)?;
    let s = cx.g.regions().slots.get(usize::from(si))?;
    let (own, seat) = (s.card, s.controller());
    // Asked again as an answer comes in, when nothing was listed first: the characteristics may be
    // none yet, in a game just loaded.
    cx.pull(ViewId::Chars).ok()?;
    let card = crate::exec::faces::door::card_of(&cx.d.view(), usize::from(si), own);
    let ab = ability_of(cx.env.derive.prog, card, u8::from(key == COST_KEY_DOOR.1))?;
    super::priced(cx, (seat, si), ab).ok()
}

/// Whether `seat` is offered an unlock at this moment, whichever permanent:
/// a main phase of their own turn with the stack empty (CR 116.2m). Asked once
/// per listing, before any permanent is read.
pub(super) fn timed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    let r = cx.g.regions();
    let main = matches!(r.turn_plan.cursor, MAIN1 | MAIN2);
    let empty = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty();
    // Engine point (CR 116.2m): offered at any time its controller has
    // priority, whoever's turn and whatever is on the stack.
    (main && empty && r.turn_plan.active == seat) || gx_state::mutant::on("unlock-any-time")
}

/// Whether `seat` may unlock door `door` of the permanent in `slot` and can
/// pay its half's cost, the moment already being right ([`timed`]; CR 116.2m,
/// 709.5e). `pot` caches the seat's mana potential across a listing.
fn now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, door): (u16, u8),
    pot: &mut Option<Afford>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (own, ok) = {
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return Ok(false);
        };
        let bit = if door == 0 { DOOR_0 } else { DOOR_1 };
        let w = r.facts.get(usize::from(slot)).copied().unwrap_or(0);
        // Engine point (CR 709.5e): an unlocked half is offered again.
        let locked =
            facts::get(w, bit) == 0 || gx_state::mutant::on("unlock-offered-when-unlocked");
        let mine = s.zone == zone::battlefield(r.n) && s.controller() == seat;
        (s.card, locked && mine && has_halves(s.status))
    };
    // CR 709.5b, 709.5e: the halves are the copiable values' (a copy of a Room).
    if !ok {
        return Ok(false);
    }
    let card = crate::exec::faces::door::card_of(&cx.d.view(), usize::from(slot), own);
    if prog.layout(card) != gx_view::ce::part::layout::ROOM {
        return Ok(false);
    }
    let Some(half) = prog.spell(card, door + 1) else {
        return Ok(false);
    };
    if prog.face(card, door + 1).no_cost {
        return Ok(false);
    }
    let ab = super::ability_for(half.cost, COST_KEY_DOOR.0, &[], false);
    let cost = super::priced(cx, (seat, slot), ab)?.cost;
    affordable(cx, (seat, COST_KEY_DOOR.0), (slot, cost, &[]), pot)
}

/// Whether a permanent of status `status` has halves to unlock: a phased-out
/// permanent is treated as though it does not exist (CR 702.26b) and a
/// face-down one has no halves and no mana cost (CR 708.2a).
fn has_halves(status: u16) -> bool {
    let hidden = zone::status::PHASED_OUT | zone::status::FACE_DOWN;
    // Engine points (CR 702.26b, 708.2a): the status is not read.
    status & hidden == 0
        || (status & zone::status::PHASED_OUT != 0
            && gx_state::mutant::on("unlock-offered-phased-out"))
        || (status & zone::status::FACE_DOWN != 0
            && crate::exec::faces::door::face_down_reads_card())
}

/// Whether `seat` controls any permanent on the battlefield that could be a
/// Room with halves to unlock (single fast scan before allocating merge buffers).
pub(super) fn has_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let bf = zone::battlefield(r.n);
    let v = cx.d.view();
    for &slot in zone::segment(r.order, r.zones, r.index, bf) {
        let si = usize::from(slot);
        let Some(s) = r.slots.get(si) else {
            continue;
        };
        if s.controller() != seat || !has_halves(s.status) {
            continue;
        }
        let card = crate::exec::faces::door::card_of(&v, si, s.card);
        if prog.layout(card) == gx_view::ce::part::layout::ROOM {
            return true;
        }
    }
    false
}

/// Appends to `out[*n..]` the unlock codes `seat` may take now, in slot order.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (out, n): (&mut [u32], &mut usize),
) -> Result<(), StepError> {
    if !timed(cx, seat) {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let (start, mut pot) = (*n, None);
    let bf = zone::battlefield(cx.g.regions().n);
    let mut k = 0;
    loop {
        let slot = {
            let r = cx.g.regions();
            let Some(&slot) = zone::segment(r.order, r.zones, r.index, bf).get(k) else {
                break;
            };
            k += 1;
            let si = usize::from(slot);
            let Some(s) = r.slots.get(si) else {
                continue;
            };
            if s.controller() != seat || !has_halves(s.status) {
                continue;
            }
            let card = crate::exec::faces::door::card_of(&cx.d.view(), si, s.card);
            if prog.layout(card) != gx_view::ce::part::layout::ROOM {
                continue;
            }
            slot
        };
        for kind in land::action::UNLOCK_LEFT..=land::action::UNLOCK_RIGHT {
            if now(cx, seat, (slot, door_of(kind)), &mut pot)? {
                let at = out.get_mut(*n).ok_or_else(super::suspend::full)?;
                *at = code(class::SPECIAL, land::operand(slot, kind as u8));
                *n += 1;
            }
        }
    }
    // The battlefield's order is not the slot order the listing keeps.
    if let Some(added) = out.get_mut(start..*n) {
        added.sort_unstable();
    }
    Ok(())
}

/// Unlocks door `kind` of the permanent in `slot` for `seat`: pays the half's
/// mana cost through a cost-only `Activate` frame (CR 116.2m, 116.3, 709.5e).
pub(in crate::control) fn act<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    kind: u8,
) -> Result<(), StepError> {
    let door = door_of(u32::from(kind));
    cx.pull(ViewId::Chars)?;
    if !timed(cx, seat) || !now(cx, seat, (slot, door), &mut None)? {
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
    super::push_cost_frame(cx, seat, src, (COST_KEY_DOOR.0 + u16::from(door), &[]))
}
