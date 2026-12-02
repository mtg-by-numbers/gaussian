//! Built-in triggered abilities for signature-bit keywords:
//! - Exalted (CR 702.83, 702.83a, 702.83b): +1/+1 until end of turn when a
//!   creature you control attacks alone (CR 506.5).
//! - Flanking (CR 702.25, 702.25a, 702.25b): -1/-1 until end of turn to a
//!   blocking creature without flanking.
//! - Ward (CR 702.21, 702.21a; Cloak CR 701.58a): counter an opponent's
//!   targeting spell or ability unless that player pays the ward cost. The
//!   code carries the whole cost: a compact form, else an index into the
//!   program's ward table (`Program::ward_costs`).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md),
//! [06-layers.md](../../../../docs/hld/06-layers.md).

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing};
use gx_state::event::emit::{
    NO_LKI, RECORD_WORDS, TRIG_RECORD_WORDS, bytes_to_words, ce_flag, dur, pending_to_bytes,
    record_to_words, stack_word,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::{copy_val, face_down, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, Program, Source, ViewId};

use super::TrigError;
use crate::control::{Ctx, GameStore, StepError};

/// Exalted trigger ability code (CR 702.83a): `stack_source` holds the lone
/// attacking creature's `ObjRef`.
pub const EXALTED_PUMP: u16 = 0x7F34;

/// Flanking trigger ability code (CR 702.25a): `stack_source` holds the
/// blocking creature's `ObjRef`.
pub const FLANKING_DEBUFF: u16 = 0x7F35;

/// Base ability code for Ward triggers (`0x7E00..=0x7EFF`, CR 702.21a):
/// bit 7 of the low byte clear: bits 0..4 hold generic pips (0..=15), bits 4..7
/// an optional single non-generic pip index + 1 (`1..=7` for W, U, B, R, G, C, S;
/// `0` none), each with count 1; bit 7 set: bits 0..7 index the program's
/// `Program::ward_costs` table (at most 128 entries).
/// `stack_source` holds the targeting spell or ability's `ObjRef`.
pub const WARD_BASE: u16 = 0x7E00;

/// Mask matching [`WARD_BASE`].
pub const WARD_MASK: u16 = 0xFF00;

/// Whether `ability` is a built-in Ward trigger code (CR 702.21a).
#[inline]
pub const fn is_ward(ability: u16) -> bool {
    ability & WARD_MASK == WARD_BASE
}

/// Whether `ability` is one of this module's keyword triggered ability codes.
#[inline]
pub const fn is_keyword_trigger(ability: u16) -> bool {
    matches!(ability, EXALTED_PUMP | FLANKING_DEBUFF) || is_ward(ability)
}

/// Bit 7 of a ward code's low byte: the cost is an index into
/// `Program::ward_costs` (bits 0..7), not packed in the code.
const WARD_TABLE: u16 = 0x80;

/// Packs a ward mana cost into a [`WARD_BASE`] ability code, whole (CR 702.21a):
/// the compact form when it round-trips exactly (generic at most 15, at most one
/// other lane, with count 1), else the index of `pips` in `prog.ward_costs()`.
/// `None` when the cost is in neither form.
pub fn encode_ward(prog: &dyn Program, pips: Pips) -> Option<u16> {
    let generic = pips.get(GENERIC).copied().unwrap_or(0);
    let mut lanes = pips
        .iter()
        .take(GENERIC)
        .enumerate()
        .filter(|&(_, &n)| n > 0);
    let first = lanes.next();
    if generic <= 15 && lanes.next().is_none() && first.is_none_or(|(_, &n)| n == 1) {
        let extra = first.map_or(0, |(i, _)| (i as u16) + 1);
        return Some(WARD_BASE | u16::from(generic) | (extra << 4));
    }
    let i = prog.ward_costs().iter().position(|c| *c == pips)?;
    u16::try_from(i)
        .ok()
        .filter(|&i| i < 128)
        .map(|i| WARD_BASE | WARD_TABLE | i)
}

/// Unpacks a [`WARD_BASE`] ability code back into its [`Pips`] cost.
pub fn ward_pips(prog: &dyn Program, ability: u16) -> Pips {
    if ability & WARD_TABLE != 0 {
        return prog
            .ward_costs()
            .get(usize::from(ability & 0x7F))
            .copied()
            .unwrap_or([0; 8]);
    }
    let mut pips = [0u8; 8];
    if let Some(g) = pips.get_mut(GENERIC) {
        *g = (ability & 0xF) as u8;
    }
    let extra = usize::from((ability >> 4) & 0x7);
    if let Some(slot) = extra.checked_sub(1).and_then(|i| pips.get_mut(i)) {
        *slot = 1;
    }
    pips
}

/// Built-in 5-op routine for Ward (CR 702.21a):
/// ```text
/// 0: PAY_COST r0, #0, #1   (ask controller of ctx.source to pay ward cost)
/// 1: PAY_COST r0, #16, #1  (pay ward cost if r0 == 1)
/// 2: JUMP_IF r0, #4        (if paid, skip counter)
/// 3: COUNTER ctx.source
/// 4: RET
/// ```
const WARD_OPS: [Op; 5] = [
    Op {
        opcode: Opcode::PayCost as u8,
        modes: (Mode::Reg as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        a: 0,
        b: 0,
        c: 1,
    },
    Op {
        opcode: Opcode::PayCost as u8,
        modes: (Mode::Reg as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        a: 0,
        b: 16,
        c: 1,
    },
    Op {
        opcode: Opcode::JumpIf as u8,
        modes: (Mode::Reg as u8) | ((Mode::Imm as u8) << 2),
        a: 0,
        b: 4,
        c: 0,
    },
    Op {
        opcode: Opcode::Counter as u8,
        modes: Mode::Ctx as u8,
        a: OpCtx::Source as u16,
        b: 0,
        c: 0,
    },
    Op {
        opcode: Opcode::Ret as u8,
        modes: 0,
        a: 0,
        b: 0,
        c: 0,
    },
];

/// Empty routine for a synthetic ward cost-only ability.
const WARD_COST_OPS: [Op; 1] = [Op {
    opcode: Opcode::Ret as u8,
    modes: 0,
    a: 0,
    b: 0,
    c: 0,
}];

/// The `Spell` view for a resolving Ward trigger (CR 702.21a).
pub fn ward_spell(ability: u16) -> Spell<'static> {
    Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops: &WARD_OPS,
        consts: &[],
        regs: 1,
        timing: Timing::Instant,
        routine: ability,
        modes: 0,
        x: false,
        divide: 0,
    }
}

/// Synthetic cost-only `Ability` for paying Ward cost `key` (CR 702.21a).
pub fn ward_cost_ability(prog: &dyn Program, key: u16) -> Option<Ability<'static>> {
    if !is_ward(key) {
        return None;
    }
    Some(Ability {
        cost: ward_pips(prog, key),
        tap: false,
        mana: false,
        effect: Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            ops: &WARD_COST_OPS,
            consts: &[],
            regs: 0,
            timing: Timing::Instant,
            routine: key,
            modes: 0,
            x: false,
            divide: 0,
        },
        costs: &[],
        identity: 0,
        zone: 0,
    })
}

/// Emits one pending keyword trigger row.
fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    controller: u8,
    source: u32,
    ability: u16,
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
        controller,
        flags: 0,
        group_at: 0,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    Ok(())
}

/// CR 702.83a, 702.83b, 506.5: when a single creature `attacker` controlled by
/// `seat` attacks alone, pends one [`EXALTED_PUMP`] trigger per non-phased-out
/// permanent `seat` controls with `kw::EXALTED`.
/// Assumes `d` holds fresh `chars`.
pub fn exalted_attacks_alone<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
    attacker: u32,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let count = {
        let r = g.regions();
        let v = d.view();
        let mut n_exalted = 0usize;
        for &slot in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            let si = usize::from(slot);
            let phased = r
                .slots
                .get(si)
                .is_none_or(|s| s.status & status::PHASED_OUT != 0);
            if !phased
                && chars::get(&v, si)
                    .is_some_and(|e| e.controller() == seat && chars::has(&e, kw::EXALTED))
            {
                n_exalted += 1;
            }
        }
        n_exalted
    };
    if count == 0 {
        return Ok(());
    }
    let batch = next_batch(g)?;
    for _ in 0..count {
        pend::<J, L, G>(g, d, log, seat, attacker, EXALTED_PUMP, batch)?;
    }
    Ok(())
}

/// CR 702.25a, 702.25b: pends one [`FLANKING_DEBUFF`] trigger controlled by
/// `attacker_ctl` targeting `blocker` (giving it -1/-1 until end of turn).
pub fn pend_flanking<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    attacker_ctl: u8,
    blocker: u32,
) -> Result<(), TrigError> {
    let batch = next_batch(g)?;
    pend::<J, L, G>(g, d, log, attacker_ctl, blocker, FLANKING_DEBUFF, batch)
}

/// The ward mana cost of `chars` entry `e` (CR 702.21a, 701.58a): cloaked
/// face-down permanents have ward `{2}`; otherwise reads `Program::ward_cost`.
fn ward_cost_of(prog: &dyn Program, e: &gx_state::store::d06_layers::ChEntry) -> Pips {
    let face = copy_val::face(e.copy);
    if face & copy_val::PROFILE != 0 {
        let mut p = [0u8; 8];
        if face & !copy_val::PROFILE == face_down::CLOAK
            && let Some(g) = p.get_mut(GENERIC)
        {
            *g = 2;
        }
        return p;
    }
    prog.ward_cost(copy_val::card(e.copy), face)
}

/// Borrowed store and derived views for inspecting granted ward entries.
struct WardRead<'a> {
    slots: &'a [gx_state::store::d01_store_identity_zones::Slot],
    ce_recs: &'a [CeRecord],
    locked: &'a [u32],
    v: &'a gx_view::derive::View<'a>,
    prog: &'a dyn Program,
}

/// Whether live layer-6 `ce_e` (with part `p`) applies to battlefield slot `si`
/// (`e` its current `chars` entry).
fn ce_reaches_slot(
    rd: &WardRead<'_>,
    ce_e: &gx_state::store::d06_layers::CeEntry,
    p: &gx_view::ce::part::Part,
    si: usize,
    e: &gx_state::store::d06_layers::ChEntry,
) -> bool {
    use gx_state::event::emit::ce_scope;
    use gx_view::ce::part::Rel;
    if let Some(set) = ce_scope::set(ce_e.scope) {
        let w = rd.slots.len() / 32;
        return rd
            .locked
            .get(set * w..(set + 1) * w)
            .is_some_and(|words| zone::bit(words, si));
    }
    if ce_e.scope != ce_scope::NONE {
        return store::resolve(rd.slots, ObjRef::from_u32(ce_e.scope)).map(usize::from) == Some(si);
    }
    let fl = &p.filter;
    let you = if ce_e.record == gx_view::ce::NO_RECORD {
        let Some(src) = store::resolve(rd.slots, ObjRef::from_u32(ce_e.src)).map(usize::from)
        else {
            return false;
        };
        let Some(src_ch) = chars::get(rd.v, src) else {
            return false;
        };
        if src_ch.flags & chars::ch_flag::LOST_ALL != 0 {
            return false;
        }
        if fl.attached {
            let linked = rd
                .slots
                .get(src)
                .and_then(|x| store::resolve(rd.slots, ObjRef::from_u32(x.attached)))
                .map(usize::from)
                == Some(si);
            if !linked {
                return false;
            }
            if fl.types_any == 0 && fl.ctl == Rel::Any {
                return true;
            }
        } else if fl.self_only {
            return src == si;
        }
        if fl.other && src == si {
            return false;
        }
        src_ch.controller()
    } else {
        rd.ce_recs
            .get(usize::from(ce_e.record))
            .map_or(0, |rec| rec.controller())
    };
    if fl.types_any != 0 && chars::types(e) & fl.types_any == 0 {
        return false;
    }
    match fl.ctl {
        Rel::Any => true,
        Rel::You => e.controller() == you,
        Rel::Opponent => e.controller() != you,
    }
}

/// Appends every ward trigger for targeted opponent permanent `si` (`e` its
/// `chars` entry, already verified to have `kw::WARD`): granted ward abilities
/// from layer-6 `Op::AddKeywords` entries carrying a non-zero ward byte in
/// `arg >> WARD_ARG`, plus printed/cloaked ward when not stripped by `LOST_ALL`.
#[cold]
#[inline(never)]
fn collect_ward_triggers(
    rd: &WardRead<'_>,
    si: usize,
    e: &gx_state::store::d06_layers::ChEntry,
    fire: &mut [(u8, u16); 16],
    nf: &mut usize,
) -> Result<(), StepError> {
    let ctl = e.controller();
    let mut granted = 0usize;
    for ce_e in gx_view::ce::entries(rd.v) {
        if ce_e.layer != layer::L6 {
            continue;
        }
        let Some(p) = gx_view::ce::part_of(rd.prog, ce_e.routine, ce_e.part) else {
            continue;
        };
        if p.op != gx_view::ce::part::Op::AddKeywords || p.arg & kw::WARD == 0 {
            continue;
        }
        let code = ((p.arg >> chars::WARD_ARG) & 0xFF) as u16;
        if code != 0 && ce_reaches_slot(rd, &ce_e, &p, si, e) {
            if let Some(dst) = fire.get_mut(*nf) {
                *dst = (ctl, WARD_BASE | code);
                *nf += 1;
            }
            granted += 1;
        }
    }
    if e.flags & chars::ch_flag::LOST_ALL == 0 {
        let printed = ward_cost_of(rd.prog, e);
        if printed != [0; 8] || granted == 0 {
            let Some(ab) = encode_ward(rd.prog, printed) else {
                return Err(super::step_error(TrigError::Full));
            };
            if let Some(dst) = fire.get_mut(*nf) {
                *dst = (ctl, ab);
                *nf += 1;
            }
        }
    }
    Ok(())
}

/// CR 702.21a, 603.2f: when stack object `stack_obj` controlled by `caster`
/// becomes cast/activated/placed with targets, pends one Ward trigger for each
/// distinct opponent-controlled permanent with `kw::WARD` among its targets.
#[inline(never)]
pub fn ward_on_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    let (first, count) = {
        let r = cx.g.regions();
        let Some(si) = store::resolve(r.slots, stack_obj) else {
            return Ok(());
        };
        let Some(run) = r
            .slots
            .get(usize::from(si))
            .and_then(|s| stack_word::run(s.targets_at))
        else {
            return Ok(());
        };
        run
    };
    let mut tgts = [0u32; 8];
    let mut nt = 0usize;
    {
        let r = cx.g.regions();
        for i in 0..count.min(8) {
            if let Some(&obj) = r.targets.get(first + i) {
                let v = obj.to_u32();
                if v >= crate::exec::SEAT_LIMIT
                    && !tgts.get(..nt).unwrap_or(&[]).contains(&v)
                    && let Some(dst) = tgts.get_mut(nt)
                {
                    *dst = v;
                    nt += 1;
                }
            }
        }
    }
    if nt == 0 {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let mut fire = [(0u8, 0u16); 16];
    let mut nf = 0usize;
    {
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        let v = cx.d.view();
        let prog = cx.env.derive.prog;
        for &t in tgts.get(..nt).unwrap_or(&[]) {
            let Some(si) = store::resolve(r.slots, ObjRef::from_u32(t)).map(usize::from) else {
                continue;
            };
            let on_bf = r
                .slots
                .get(si)
                .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0);
            if !on_bf {
                continue;
            }
            if let Some(e) = chars::get(&v, si)
                && chars::has(&e, kw::WARD)
                && e.controller() != caster
            {
                let rd = WardRead {
                    slots: r.slots,
                    ce_recs: r.ce,
                    locked: r.locked,
                    v: &v,
                    prog,
                };
                collect_ward_triggers(&rd, si, &e, &mut fire, &mut nf)?;
            }
        }
    }
    if nf == 0 {
        return Ok(());
    }
    let batch = cx.batch()?;
    for &(ctl, ab) in fire.get(..nf).unwrap_or(&[]) {
        pend::<J, L, G>(cx.g, cx.d, cx.log, ctl, stack_obj.to_u32(), ab, batch)
            .map_err(super::step_error)?;
    }
    Ok(())
}

/// Resolves an [`EXALTED_PUMP`] (`+1/+1`) or [`FLANKING_DEBUFF`] (`-1/-1`)
/// trigger by emitting one `CeAdd` with [`gx_view::ce::BUILTIN_MOD_PT_ROUTINE`]
/// (`layer::L7C`, `dur::EOT`) scoped to `obj.stack_source` if still on the
/// battlefield.
pub(super) fn resolve_pt_mod<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    si: usize,
    dp: i16,
    dt: i16,
) -> Result<(), TrigError> {
    let (target, ctl) = match g.regions().slots.get(si) {
        Some(s) => (s.stack_source, s.controller()),
        None => return Ok(()),
    };
    let on_bf = {
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        store::resolve(r.slots, ObjRef::from_u32(target))
            .and_then(|ti| r.slots.get(usize::from(ti)))
            .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT == 0)
    };
    if !on_bf {
        return Ok(());
    }
    let k = {
        let r = g.regions();
        (0..r.ce.len()).find(|&k| {
            r.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
        })
    };
    let Some(k) = k else {
        return Err(TrigError::Full);
    };
    let mut rec = CeRecord {
        src: target,
        until: 0,
        scope: target,
        routine: gx_view::ce::BUILTIN_MOD_PT_ROUTINE,
        part: 0,
        layer: layer::L7C,
        dur_kind: dur::END_OF_TURN,
        regs: [dp, dt, 0],
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    rec.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(&rec, &mut words);
    let batch = next_batch(g)?;
    emit::<J, L, G>(
        g,
        d,
        log,
        &Event::new(K::CeAdd, batch).with_c(k as u32),
        &words,
    )?;
    Ok(())
}
