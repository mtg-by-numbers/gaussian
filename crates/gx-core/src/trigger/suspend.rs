//! Suspend's two triggered abilities, which function in exile (CR 702.62a):
//! "At the beginning of your upkeep, if this card is suspended, remove a time
//! counter from it," and "When the last time counter is removed from this
//! card, if it's exiled, you may play it without paying its mana cost if able.
//! If you don't, it remains exiled. If you cast a creature spell this way, it
//! gains haste until you lose control of the spell or the permanent it
//! becomes." A card is suspended when it is in exile, has suspend and has a
//! time counter on it (CR 702.62b).
//!
//! - [`upkeep`] pends one [`SUSPEND_UPKEEP`] for each suspended card the
//!   active seat owns as its upkeep begins (the `Step` frame's actions,
//!   CR 503.1), controlled by that seat (the owner controls a card in exile,
//!   CR 108.4a). Its routine ([`spell`]) removes one time counter from the
//!   card when it is still in exile (CR 603.4, 400.7).
//! - [`pend_last`] (phase 4 of a batch) pends one [`SUSPEND_CAST`] for each
//!   card with suspend in exile that a `RemoveCounters` row of the batch left
//!   with no time counter. Its routine offers the play (`CAST` with
//!   `cast_flag::FREE | MAY | SUSPEND | PLAY`: a land face as the turn's land
//!   play, CR 305.2; else a cast during resolution, CR 608.2g,
//!   so timing is ignored and the cast is the alternative cost of CR 118.9,
//!   702.62d); a declined or impossible cast leaves the card in exile. The
//!   haste is the suspend mark `control::resolve` stages as the creature
//!   spell enters (`marks::link::SUSPEND_HASTE`, `gx_view::ce::riot`).
//!
//! Cost: a program with no suspend card ([`Program::has_suspend`] false) pays
//! one flag test per upkeep and per batch that is not quiet; otherwise one
//! walk of the exile zone per upkeep and one pass over a batch's rows.

use super::*;
use crate::exec::cast_flag;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_view::sba_cand::{counter, counters_in};

/// The last-counter trigger's ability code, from the engine mark registry.
pub use crate::marks::routine::SUSPEND_CAST;
/// The upkeep trigger's ability code, from the engine mark registry.
pub use crate::marks::routine::SUSPEND_UPKEEP;

const fn op(opcode: Opcode, modes: u8, a: u16, b: u16, c: u16) -> Op {
    Op::new(opcode, modes, a, b, c)
}

const REG: u8 = Mode::Reg as u8;
const IMM: u8 = Mode::Imm as u8;

/// `LOAD r0, ctx.source`.
const LOAD_SOURCE: Op = op(
    Opcode::Load,
    REG | (Mode::Ctx as u8) << 2,
    0,
    Ctx::Source as u16,
    0,
);

/// Built-in 5-op routine for [`SUSPEND_UPKEEP`] (CR 702.62a):
/// ```text
/// 0: LOAD r0, ctx.source            // the card in exile
/// 1: TEST r1, #0, r0                // still in exile (CR 400.7, 603.4)
/// 2: JUMP_IF_NOT r1, #4
/// 3: REMOVE_COUNTERS r0, #TIME, #1
/// 4: RET
/// ```
const UPKEEP_OPS: [Op; 5] = [
    LOAD_SOURCE,
    op(Opcode::Test, REG | IMM << 2 | REG << 4, 1, 0, 0),
    op(Opcode::JumpIfNot, REG | IMM << 2, 1, 4, 0),
    op(
        Opcode::RemoveCounters,
        REG | IMM << 2 | IMM << 4,
        0,
        counter::TIME as u16,
        1,
    ),
    op(Opcode::Ret, 0, 0, 0, 0),
];

/// Built-in 6-op routine for [`SUSPEND_CAST`] (CR 702.62a, 702.62d):
/// ```text
/// 0: LOAD r0, ctx.source            // the card in exile
/// 1: TEST r1, #0, r0                // "if it's exiled" (CR 603.4, 400.7)
/// 2: JUMP_IF_NOT r1, #5
/// 3: SET_ADD s0, r0, #0
/// 4: CAST s0, #(FREE | MAY | SUSPEND | PLAY), #0xFFFF
/// 5: RET                            // not cast: it remains exiled
/// ```
const CAST_OPS: [Op; 6] = [
    LOAD_SOURCE,
    op(Opcode::Test, REG | IMM << 2 | REG << 4, 1, 0, 0),
    op(Opcode::JumpIfNot, REG | IMM << 2, 1, 5, 0),
    op(Opcode::SetAdd, IMM | REG << 2 | IMM << 4, 0, 0, 0),
    op(
        Opcode::Cast,
        IMM | IMM << 2 | IMM << 4,
        0,
        cast_flag::FREE | cast_flag::MAY | cast_flag::SUSPEND | cast_flag::PLAY,
        0xFFFF,
    ),
    op(Opcode::Ret, 0, 0, 0, 0),
];

/// [`CAST_OPS`] as the wrong engine (scoped point `SuspendCastPaysManaCost`)
/// runs it: the cast pays the mana cost (CR 702.62d).
const CAST_OPS_PAID: [Op; 6] = {
    let mut o = CAST_OPS;
    o[4].b = cast_flag::MAY | cast_flag::SUSPEND | cast_flag::PLAY;
    o
};

/// [`CAST_OPS`] as the wrong engine (scoped point `SuspendNeverPlaysLand`) runs it: a land face is
/// not offered (CR 702.62a, 305.2).
const CAST_OPS_NO_LAND: [Op; 6] = {
    let mut o = CAST_OPS;
    o[4].b = cast_flag::FREE | cast_flag::MAY | cast_flag::SUSPEND;
    o
};

/// The `Spell` view of suspend's trigger `code`, resolved through
/// `control::resolve`; `None` for any other code.
pub fn spell(code: u16) -> Option<Spell<'static>> {
    let (ops, regs): (&'static [Op], u8) = match code {
        SUSPEND_UPKEEP => (&UPKEEP_OPS, 2),
        SUSPEND_CAST if gx_state::mutant::on("suspend-cast-pays-mana-cost") => {
            (&CAST_OPS_PAID, (1 << 4) | 8)
        }
        SUSPEND_CAST if gx_state::mutant::on("suspend-never-plays-land") => {
            (&CAST_OPS_NO_LAND, (1 << 4) | 8)
        }
        // One set register (`s0`, high nibble 1) for `SET_ADD` / `CAST`.
        SUSPEND_CAST => (&CAST_OPS, (1 << 4) | 8),
        _ => return None,
    };
    Some(Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops,
        consts: &super::siege::EXILE_FILTER,
        regs,
        timing: Timing::Instant,
        routine: code,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    })
}

/// Whether the live card in `slot` is one with suspend in exile, face up, with
/// `time` time counters by `has` (CR 702.62b: suspended with one or more). It has
/// suspend when it is printed on the card or an effect gave it (CR 702.62a).
fn exiled_with<M>(
    prog: &dyn Program,
    r: &gx_state::event::Regions<'_, M>,
    slot: u16,
    has: impl Fn(u32) -> bool,
) -> bool {
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return false;
    };
    let obj = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    s.zone == zone::exile(r.n)
        && s.status & status::FACE_DOWN == 0
        && has(counters_in(r.counter_spill, s, counter::TIME))
        && (prog.suspend(s.card).is_some()
            || given(r, obj) && !gx_state::mutant::on("given-suspend-unread"))
}

/// Whether an effect gave the exiled card `obj` suspend (CR 702.62a).
fn given<M: ?Sized>(r: &gx_state::event::Regions<'_, M>, obj: ObjRef) -> bool {
    let link = crate::marks::link::GIVEN_SUSPEND;
    crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|l| l.owner == obj.to_u32() && l.link == link)
}

/// Marks the exiled card in slot `si` as one with suspend when an effect gave it that, for a
/// filter `f` that asks for a keyword family (CR 702.62a, 702.62b).
#[inline]
pub(crate) fn fill_given<M: ?Sized>(
    c: &mut gx_prog::filter::Candidate,
    f: &gx_prog::filter::Filter,
    r: &gx_state::event::Regions<'_, M>,
    si: usize,
) {
    if !f.reads_family() || gx_state::mutant::on("given-suspend-no-family") {
        return;
    }
    let slot = si as u16;
    let here = r.slots.get(si).filter(|s| s.zone == zone::exile(r.n));
    if here.is_some_and(|s| {
        let incarnation = s.incarnation;
        given(r, ObjRef { slot, incarnation })
    }) {
        c.family |= gx_prog::filter::atom::family::SUSPEND;
    }
}

/// Emits one `TriggerPend` of `ability` from `source`, controlled by `owner`.
fn pend_one<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (source, owner, ability): (u32, u8, u16),
    batch: u16,
) -> Result<(), TrigError> {
    let p = Pending {
        source,
        subject: 0,
        ability,
        amount: 0,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: owner,
        flags: 0,
        group_at: 0,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    Ok(())
}

/// The beginning of `seat`'s upkeep (CR 503.1, 702.62a): one
/// [`SUSPEND_UPKEEP`] for each suspended card `seat` owns, in one batch of
/// their own, in exile order.
pub fn upkeep<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    seat: u8,
) -> Result<(), TrigError> {
    // The wrong engine (scoped point `SuspendUpkeepIgnored`) never ticks.
    if !prog.has_suspend() || gx_state::mutant::on("suspend-upkeep-ignored") {
        return Ok(());
    }
    // The wrong engine (scoped point `SuspendTicksWithoutCounters`) ticks a
    // card with no time counter, which is not suspended (CR 702.62b).
    let bare = gx_state::mutant::on("suspend-ticks-without-counters");
    let mut batch = None;
    let mut i = 0;
    loop {
        let found = {
            let r = g.regions();
            let ex = zone::segment(r.order, r.zones, r.index, zone::exile(r.n));
            ex.iter().skip(i).enumerate().find_map(|(k, &slot)| {
                let s = r.slots.get(usize::from(slot))?;
                (s.owner() == seat && exiled_with(prog, &r, slot, |t| bare || t > 0)).then(|| {
                    let o = ObjRef {
                        slot,
                        incarnation: s.incarnation,
                    };
                    (i + k, o.to_u32())
                })
            })
        };
        let Some((at, obj)) = found else {
            return Ok(());
        };
        i = at + 1;
        let b = match batch {
            Some(b) => b,
            None => *batch.insert(next_batch(g)?),
        };
        pend_one::<J, L, G>((g, d, log), (obj, seat, SUSPEND_UPKEEP), b)?;
    }
}

/// Whether `ev` removes time counters from an object.
fn removes_time(ev: &Event) -> bool {
    ev.event_kind() == Some(K::RemoveCounters)
        && ev.a != 0
        && (ev.c() & 0xff) as u8 == counter::TIME
        && (ev.c() >> 8) > 0
}

/// Whether `rows` removes a time counter, so the batch is never quiet: one
/// flag test when the program has no suspend card.
#[inline]
pub fn any(prog: &dyn Program, rows: &[Event]) -> bool {
    prog.has_suspend() && rows.iter().any(removes_time)
}

/// Phase 4: one [`SUSPEND_CAST`] for each card with suspend in exile that a
/// row of `rows` took the last time counter from, controlled by its owner
/// (CR 702.62a, 603.3). A card two rows touch triggers once.
pub fn pend_last<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    (rows, batch): (&[Event], u16),
) -> Result<(), TrigError> {
    // The wrong engine (scoped point `SuspendLastCounterIgnored`) never casts.
    if !any(prog, rows) || gx_state::mutant::on("suspend-last-counter-ignored") {
        return Ok(());
    }
    for (k, ev) in rows.iter().enumerate() {
        if !removes_time(ev) || rows.iter().take(k).any(|e| removes_time(e) && e.a == ev.a) {
            continue;
        }
        let owner = {
            let r = g.regions();
            gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                .filter(|&si| exiled_with(prog, &r, si, |t| t == 0))
                .and_then(|si| r.slots.get(usize::from(si)))
                .map(|s| s.owner())
        };
        if let Some(owner) = owner {
            pend_one::<J, L, G>((g, d, log), (ev.a, owner, SUSPEND_CAST), batch)?;
        }
    }
    Ok(())
}
