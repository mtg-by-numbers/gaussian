//! Siege intrinsic defeat triggered ability (CR 310.12, 310.12b):
//! "When the last defense counter is removed from this permanent, exile it,
//! then you may cast it transformed without paying its mana cost."
//!
//! Observation runs on a cold path in `act` gated by `prog.siege_subtype() != 0`
//! and the presence of a `RemoveCounters` row for `counter::DEFENSE`, adding
//! zero overhead to non-Siege games. One batch watches up to [`WATCH_MAX`]
//! distinct Sieges (more returns [`TrigError::Full`], a counted capacity stall,
//! never a dropped trigger) and nets defense counters added in the same batch
//! when deciding whether a departed Siege lost its last defense counter.

use super::*;
use crate::exec::cast_flag;
use gx_prog::filter::sig;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::SEAT_NONE;
use gx_state::zone::status;
use gx_view::ce::part::zone_bit;
use gx_view::sba_cand::{self, counter};

/// Intrinsic ability code for the Siege defeat trigger (CR 310.12b), from the
/// engine mark registry. `ABILITY_RECORD` is clear; `control::resolve::effect_of`
/// dispatches it to [`spell`], keeping `stack_source` equal to the Siege
/// permanent's `ObjRef` so CR 704.5v sees it as a trigger whose source is that
/// Siege.
pub use crate::marks::routine::SIEGE_DEFEAT;

/// Encoded 1-clause filter matching an object in the exile zone (`zone == EXILE`).
pub(super) const EXILE_FILTER: [u32; 10] = {
    let mask = 0xFFu128 << sig::ZONE;
    let want = (zone_bit::EXILE as u128) << sig::ZONE;
    [
        1, // n = 1 clause, atoms_n = 0
        mask as u32,
        (mask >> 32) as u32,
        (mask >> 64) as u32,
        (mask >> 96) as u32,
        want as u32,
        (want >> 32) as u32,
        (want >> 64) as u32,
        (want >> 96) as u32,
        0, // patch = NONE
    ]
};

/// Built-in 9-op routine for [`SIEGE_DEFEAT`] (CR 310.12b):
/// ```text
/// 0: LOAD r0, ctx.source
/// 1: EXILE r0
/// 2: EQ r1, r0, ctx.source
/// 3: JUMP_IF r1, #8
/// 4: TEST r1, #0, r0          // EXILE_FILTER: must be in exile
/// 5: JUMP_IF_NOT r1, #8
/// 6: SET_ADD s0, r0, #0       // 0 = add, 1 = remove
/// 7: CAST s0, #(FREE | MAY | TRANSFORMED), #0xFFFF
/// 8: RET
/// ```
const SIEGE_DEFEAT_OPS: [Op; 9] = [
    Op {
        opcode: Opcode::Load as u8,
        modes: (Mode::Reg as u8) | ((Mode::Ctx as u8) << 2),
        a: 0,
        b: Ctx::Source as u16,
        c: 0,
    },
    Op {
        opcode: Opcode::Exile as u8,
        modes: Mode::Reg as u8,
        a: 0,
        b: 0,
        c: 0,
    },
    Op {
        opcode: Opcode::Eq as u8,
        modes: (Mode::Reg as u8) | ((Mode::Reg as u8) << 2) | ((Mode::Ctx as u8) << 4),
        a: 1,
        b: 0,
        c: Ctx::Source as u16,
    },
    Op {
        opcode: Opcode::JumpIf as u8,
        modes: (Mode::Reg as u8) | ((Mode::Imm as u8) << 2),
        a: 1,
        b: 8,
        c: 0,
    },
    Op {
        opcode: Opcode::Test as u8,
        modes: (Mode::Reg as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Reg as u8) << 4),
        a: 1,
        b: 0,
        c: 0,
    },
    Op {
        opcode: Opcode::JumpIfNot as u8,
        modes: (Mode::Reg as u8) | ((Mode::Imm as u8) << 2),
        a: 1,
        b: 8,
        c: 0,
    },
    Op {
        opcode: Opcode::SetAdd as u8,
        modes: (Mode::Imm as u8) | ((Mode::Reg as u8) << 2) | ((Mode::Imm as u8) << 4),
        a: 0,
        b: 0,
        c: 0,
    },
    Op {
        opcode: Opcode::Cast as u8,
        modes: (Mode::Imm as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        a: 0,
        b: cast_flag::FREE | cast_flag::MAY | cast_flag::TRANSFORMED,
        c: 0xFFFF,
    },
    Op {
        opcode: Opcode::Ret as u8,
        modes: 0,
        a: 0,
        b: 0,
        c: 0,
    },
];

/// The `Spell` view for [`SIEGE_DEFEAT`], resolved through `control::resolve`.
/// Declares 1 set register (`s0`, high nibble = 1) so `FrameResolve` allocates
/// its set tail for `SET_ADD` / `CAST`.
pub fn spell() -> Spell<'static> {
    Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops: &SIEGE_DEFEAT_OPS,
        consts: &EXILE_FILTER,
        regs: (1 << 4) | 8,
        timing: Timing::Instant,
        routine: SIEGE_DEFEAT,
        modes: 0,
        x: false,
        divide: 0,
        gift: false,
    }
}

/// Maximum distinct Sieges watched for defense-counter removal in one batch;
/// a batch touching more returns [`TrigError::Full`] (a counted capacity stall,
/// never a dropped trigger).
pub const WATCH_MAX: usize = 16;

/// One battlefield Siege losing defense counters in the current batch, with
/// its pre-batch defense count and the defense counters added and removed by
/// the batch's rows.
#[derive(Clone, Copy, Default)]
struct Candidate {
    obj: u32,
    ctl: u8,
    pre: u32,
    added: u32,
    removed: u32,
}

/// Pre-batch Siege defense-removal candidates observed before phase 3 (up to
/// [`WATCH_MAX`] distinct Sieges per batch; overflow returns
/// [`TrigError::Full`]).
#[derive(Clone, Copy)]
pub struct SiegeWatch {
    items: [Candidate; WATCH_MAX],
    n: usize,
}

impl SiegeWatch {
    /// No Siege defense removals in this batch.
    pub const EMPTY: Self = Self {
        items: [Candidate {
            obj: 0,
            ctl: 0,
            pre: 0,
            added: 0,
            removed: 0,
        }; WATCH_MAX],
        n: 0,
    };

    /// Whether any Siege candidate was recorded.
    #[inline]
    pub const fn any(&self) -> bool {
        self.n != 0
    }
}

/// Fast-path test: whether `prog` defines a Siege subtype and `rows` holds a
/// `RemoveCounters` removing `> 0` defense counters from an object. Costs one
/// `siege_subtype() == 0` compare when the program has no Sieges.
#[inline]
pub fn has_defense_removal(prog: &dyn Program, rows: &[Event]) -> bool {
    prog.siege_subtype() != 0
        && rows.iter().any(|ev| {
            ev.event_kind() == Some(K::RemoveCounters)
                && ev.seat() == SEAT_NONE
                && (ev.c() & 0xff) as u8 == counter::DEFENSE
                && (ev.c() >> 8) > 0
        })
}

/// Non-zero defense counter amount on an object counter event of `kind`.
#[inline]
fn defense_counter_delta(ev: &Event, kind: K) -> Option<u32> {
    if ev.event_kind() != Some(kind)
        || ev.seat() != SEAT_NONE
        || (ev.c() & 0xff) as u8 != counter::DEFENSE
    {
        return None;
    }
    let amt = ev.c() >> 8;
    (amt > 0).then_some(amt)
}

/// Adds defense counters placed by `AddCounters` rows in the same batch onto
/// each already-recorded Siege candidate so departed Sieges net batch adds.
fn accumulate_defense_adds(out: &mut SiegeWatch, rows: &[Event]) {
    for ev in rows {
        let Some(amt) = defense_counter_delta(ev, K::AddCounters) else {
            continue;
        };
        if let Some(existing) = out
            .items
            .get_mut(..out.n)
            .and_then(|s| s.iter_mut().find(|c| c.obj == ev.a))
        {
            existing.added = existing.added.saturating_add(amt);
        }
    }
}

/// Cold pre-batch capture: records up to [`WATCH_MAX`] distinct battlefield
/// Sieges with abilities that currently have `> 0` defense counters and are
/// losing defense counters in `rows` (returning [`TrigError::Full`] if another
/// distinct Siege would not fit), and totals defense counters added in `rows`
/// for each recorded Siege. Caller must have checked [`has_defense_removal`].
#[cold]
#[inline(never)]
pub fn watch_batch_cold<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &[Event],
) -> Result<SiegeWatch, TrigError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(TrigError::Derive)?;
    let mut out = SiegeWatch::EMPTY;
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let v = d.view();
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    for ev in rows {
        let Some(amt) = defense_counter_delta(ev, K::RemoveCounters) else {
            continue;
        };
        if let Some(existing) = out
            .items
            .get_mut(..out.n)
            .and_then(|s| s.iter_mut().find(|c| c.obj == ev.a))
        {
            existing.removed = existing.removed.saturating_add(amt);
            continue;
        }
        let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a)).map(usize::from)
        else {
            continue;
        };
        let Some(s) = r
            .slots
            .get(si)
            .filter(|s| s.zone == bf && s.status & hidden == 0)
        else {
            continue;
        };
        let pre = sba_cand::counters_in(r.counter_spill, s, counter::DEFENSE);
        if pre == 0 {
            continue;
        }
        let Some(ch) = chars::get(&v, si) else {
            continue;
        };
        if ch.flags & chars::ch_flag::LOST_ALL != 0 || !sba_cand::is_siege(pcx.prog, &ch) {
            continue;
        }
        let Some(dst) = out.items.get_mut(out.n) else {
            return Err(TrigError::Full);
        };
        *dst = Candidate {
            obj: ev.a,
            ctl: ch.controller(),
            pre,
            added: 0,
            removed: amt,
        };
        out.n += 1;
    }
    if out.n != 0 {
        accumulate_defense_adds(&mut out, rows);
    }
    Ok(out)
}

/// Phase 4: for every watched Siege that now has 0 defense counters (or left
/// the battlefield in this batch with `removed >= pre + added`), pends one
/// [`SIEGE_DEFEAT`] triggered ability with `source = obj` (CR 310.12b).
#[cold]
#[inline(never)]
pub fn pend_defeated<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    watch: &SiegeWatch,
    batch: u16,
) -> Result<(), TrigError> {
    for c in watch.items.iter().take(watch.n) {
        let zero_now = {
            let r = g.regions();
            match gx_state::store::resolve(r.slots, ObjRef::from_u32(c.obj)).map(usize::from) {
                Some(si) => r.slots.get(si).is_some_and(|s| {
                    sba_cand::counters_in(r.counter_spill, s, counter::DEFENSE) == 0
                }),
                None => c.removed >= c.pre.saturating_add(c.added),
            }
        };
        if !zero_now {
            continue;
        }
        let p = Pending {
            source: c.obj,
            subject: 0,
            ability: SIEGE_DEFEAT,
            amount: 0,
            batch,
            source_lki: NO_LKI,
            subject_lki: NO_LKI,
            controller: c.ctl,
            flags: 0,
            group_at: 0,
            reserve: 0,
        };
        let mut w = [0u16; TRIG_RECORD_WORDS];
        bytes_to_words(&pending_to_bytes(&p), &mut w);
        emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    }
    Ok(())
}
