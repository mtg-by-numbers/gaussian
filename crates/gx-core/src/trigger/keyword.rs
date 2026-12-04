//! Built-in triggered abilities for signature-bit keywords:
//! - Exalted (CR 702.83, 702.83a, 702.83b): +1/+1 until end of turn when a
//!   creature you control attacks alone (CR 506.5).
//! - Flanking (CR 702.25, 702.25a, 702.25b): -1/-1 until end of turn to a
//!   blocking creature without flanking.
//! - Ward (CR 702.21, 702.21a; Cloak CR 701.58a): counter an opponent's
//!   targeting spell or ability unless that player pays the ward cost. The
//!   code carries the whole cost: a compact mana form, else an index into the
//!   program's ward table (`Program::ward_costs`); a life cost ("ward - pay N
//!   life", CR 119.4) is its own base code with N in the low byte, paid by
//!   the life legs [`ward_life::legs`] serves.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md),
//! [06-layers.md](../../../../docs/hld/06-layers.md).

use gx_prog::filter as pf;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing};
use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, ce_scope, pending_to_bytes, stack_word,
};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeEntry, CeRecord, ChEntry};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::{Op as CeOp, Part, Rel, copy_val, face_down, layer, static_cond};
use gx_view::ce::{self, NO_RECORD};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, Program, ViewId};

use super::TrigError;
use crate::control::{Ctx, GameStore, StepError};

mod combat;
mod instances;
pub(crate) use instances::flanking as flanking_instances;
mod pt_mod;
pub use combat::{exalted_attacks_alone, pend_flanking};
pub(crate) use pt_mod::resolve as resolve_pt_mod;
mod ward_life;

/// Exalted trigger ability code (CR 702.83a), in the engine's reserved
/// `0x7C00..=0x7FFF` (D-1459-29): `stack_source` holds the lone attacking
/// creature's `ObjRef`. From the engine mark registry.
pub use crate::marks::routine::EXALTED_PUMP;

/// Flanking trigger ability code (CR 702.25a), in the reserved region:
/// `stack_source` holds the blocking creature's `ObjRef`. From the engine mark
/// registry.
pub use crate::marks::routine::FLANKING_DEBUFF;

/// Base ability code for Ward triggers (`0x7E00..=0x7EFF`, CR 702.21a), in the
/// reserved region: bit 7 of the low byte clear: bits 0..4 hold generic pips
/// (0..=15), bits 4..7 an optional single non-generic pip index + 1 (`1..=7` for
/// W, U, B, R, G, C, S; `0` none), each with count 1; bit 7 set: bits 0..7 index
/// the program's `Program::ward_costs` table (at most 128 entries).
/// `stack_source` holds the targeting spell or ability's `ObjRef`. From the
/// engine mark registry.
pub use crate::marks::routine::WARD_BASE;

/// Base ability code for a Ward trigger whose cost is N life (`0x7D00..=0x7DFF`,
/// CR 702.21a, 119.4), in the reserved region: the low byte holds N (1..=15).
/// `stack_source` holds the targeting spell or ability's `ObjRef`, as for
/// [`WARD_BASE`].
pub const WARD_LIFE_BASE: u16 = 0x7D00;

/// The first id the engine mints for itself (D-1459-29): `0x7C00..=0x7FFF` is
/// reserved for the codes above, and no program routine id may reach it (the
/// real-card program's windows all end below `0x6800`), so a routine id is
/// never read as a keyword code (CR 118.12, 608.2c).
pub const ENGINE_BASE: u16 = 0x7C00;

/// Mask matching a Ward base code, [`WARD_BASE`] or [`WARD_LIFE_BASE`].
pub const WARD_MASK: u16 = 0xFF00;

/// Whether `ability` is a built-in Ward trigger code (CR 702.21a).
#[inline]
pub const fn is_ward(ability: u16) -> bool {
    matches!(ability & WARD_MASK, WARD_BASE | WARD_LIFE_BASE)
}

/// The N of a [`WARD_LIFE_BASE`] code (0 for any other code).
#[inline]
pub const fn ward_life_n(ability: u16) -> u8 {
    if ability & WARD_MASK == WARD_LIFE_BASE {
        return (ability & 0xFF) as u8;
    }
    0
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
    // A life ward pays no mana: its cost is `ward_life::legs`, not pips.
    if ability & WARD_MASK == WARD_LIFE_BASE {
        return [0; 8];
    }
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
        gift: false,
    }
}

/// Synthetic cost-only `Ability` for paying Ward cost `key` (CR 702.21a).
/// A life ward's cost is one `leg::LIFE` leg of N life (CR 119.4); a mana
/// ward's is its [`Pips`].
pub fn ward_cost_ability(prog: &dyn Program, key: u16) -> Option<Ability<'static>> {
    if !is_ward(key) {
        return None;
    }
    let n = ward_life_n(key);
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
            gift: false,
        },
        costs: ward_life::legs(n),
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

// The combat keyword triggers live in the [`combat`] child module
// ([`exalted_attacks_alone`], [`pend_flanking`], CR 702.83a, 702.25a);
// [`pend`] and the ability codes below are shared with them.

/// The initial layer-0/cloaked ward trigger code of `chars` entry `e` before
/// layer 6 (CR 702.21a, 701.58a): cloaked face-down permanents start with
/// ward `{2}`; otherwise returns `Some(code)` only when the entry's face has
/// printed `kw::WARD`.
fn initial_ward(prog: &dyn Program, e: &ChEntry) -> Result<Option<u16>, StepError> {
    let face = copy_val::face(e.copy);
    if face & copy_val::PROFILE != 0 {
        if face & !copy_val::PROFILE != face_down::CLOAK {
            return Ok(None);
        }
        let mut p = [0u8; 8];
        if let Some(g) = p.get_mut(GENERIC) {
            *g = 2;
        }
        return Ok(encode_ward(prog, p));
    }
    let card = copy_val::card(e.copy);
    if prog.face(card, face).keywords & kw::WARD == 0 {
        return Ok(None);
    }
    // CR 702.21a, 119.4: "ward - pay N life" carries N, not a mana cost.
    let n = prog.ward_life(card, face);
    if (1..=15).contains(&n) {
        return Ok(Some(WARD_LIFE_BASE | u16::from(n)));
    }
    let Some(ab) = encode_ward(prog, prog.ward_cost(card, face)) else {
        return Err(super::step_error(TrigError::Full));
    };
    Ok(Some(ab))
}

/// Borrowed store and derived views for inspecting granted ward entries.
pub(super) struct WardRead<'a> {
    slots: &'a [Slot],
    /// The counter spill pool: keyword counters (CR 122.1b) live there.
    spill: &'a [gx_state::store::d01_store_identity_zones::CounterCell],
    /// The links pool: a chosen-type or chosen-colour filter atom reads the
    /// source's entry choice from it (CR 607.2).
    links: &'a [LinkedAbilityRecord],
    links_free: &'a [u32],
    ce_recs: &'a [CeRecord],
    locked: &'a [u32],
    v: &'a gx_view::derive::View<'a>,
    prog: &'a dyn Program,
    /// The seat records: a `CITYS_BLESSING` static's designation is read
    /// from its controller's (CR 702.131c).
    seats: &'a [gx_state::store::d01_store_identity_zones::Seat],
}

/// Whether multi-part static `ce_e` already started in a layer before layer 6
/// (CR 613.6).
pub(super) fn started_before_l6(rd: &WardRead<'_>, ce_e: &CeEntry) -> bool {
    ce_e.flags & ce::flag::MULTI != 0
        && ce::entries(rd.v).any(|o| o.effect == ce_e.effect && o.layer < layer::L6)
}

/// Whether slot `si` (`e` its `chars` entry) passes `ce_e`'s program filter `f`
/// (mirroring `gx_view::chars::scope::program_filter`, CR 611.3a).
fn passes_part_filter(
    rd: &WardRead<'_>,
    ce_e: &CeEntry,
    f: &pf::Filter,
    you: u8,
    si: usize,
    e: &ChEntry,
) -> bool {
    let Some(slot) = rd.slots.get(si) else {
        return false;
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let cand = chars::candidate(rd.prog, e, obj, f, Some(slot));
    let attached = if f.reads_attached() {
        store::resolve(rd.slots, ObjRef::from_u32(ce_e.src))
            .and_then(|s| rd.slots.get(usize::from(s)))
            .map(|x| x.attached)
            .filter(|&a| a != 0 && store::resolve(rd.slots, ObjRef::from_u32(a)).is_some())
            .unwrap_or(0)
    } else {
        0
    };
    let mut fcx = pf::FilterCx {
        controller: you,
        source: ce_e.src,
        attached,
        source_card: 0,
        ..pf::FilterCx::default()
    };
    // CR 607.2: the static's own choice, read only for an atom that asks for
    // it.
    if f.reads_chosen() {
        crate::chosen::set_cx(
            &mut fcx,
            crate::chosen::marks_in(rd.links, rd.links_free, ce_e.src),
        );
    }
    pf::test(f, &cand, &fcx)
}

/// Result of resolving a static entry's source and attachment/self/other
/// scope tests against target slot `si`.
enum ScopeCheck {
    Hit,
    Miss,
    Test(u8),
}

/// Evaluates the static-source side of `ce_e` against `si`: resolves the
/// source, drops sources stripped earlier in layer 6, and handles `attached`,
/// `self_only`/`cda` and `other`.
fn static_scope(
    rd: &WardRead<'_>,
    ce_e: &CeEntry,
    p: &Part,
    si: usize,
    has_pf: bool,
    stripped: &[u16],
) -> ScopeCheck {
    let Some(src) = store::resolve(rd.slots, ObjRef::from_u32(ce_e.src)).map(usize::from) else {
        return ScopeCheck::Miss;
    };
    let Some(src_ch) = chars::get(rd.v, src) else {
        return ScopeCheck::Miss;
    };
    // CR 702.131c, 702.131d: a static whose condition is the city's blessing
    // functions only while its controller holds it, read from the Layer-2
    // controller exactly as `chars` reads it (`ce::seat_blessed`).
    if ce_e.reserve == u16::from(static_cond::CITYS_BLESSING)
        && !rd
            .seats
            .get(usize::from(src_ch.controller()))
            .is_some_and(|s| s.designations & (1u8 << designation::CITYS_BLESSING) != 0)
    {
        return ScopeCheck::Miss;
    }
    if (stripped.contains(&(src as u16))
        || (p.op != CeOp::RemoveAll && src_ch.flags & chars::ch_flag::LOST_ALL != 0))
        && !started_before_l6(rd, ce_e)
    {
        return ScopeCheck::Miss;
    }
    let fl = &p.filter;
    if fl.attached {
        let linked = rd
            .slots
            .get(src)
            .and_then(|x| store::resolve(rd.slots, ObjRef::from_u32(x.attached)))
            .map(usize::from)
            == Some(si);
        if !linked {
            return ScopeCheck::Miss;
        }
        if fl.types_any == 0 && fl.ctl == Rel::Any && !has_pf {
            let live = rd
                .slots
                .get(si)
                .is_some_and(|s| s.status & status::PHASED_OUT == 0);
            return if live {
                ScopeCheck::Hit
            } else {
                ScopeCheck::Miss
            };
        }
    } else if fl.self_only || p.cda {
        return if src == si {
            ScopeCheck::Hit
        } else {
            ScopeCheck::Miss
        };
    }
    if fl.other && src == si {
        return ScopeCheck::Miss;
    }
    ScopeCheck::Test(src_ch.controller())
}

/// Whether live layer-6 `ce_e` (with part `p`) applies to battlefield slot `si`
/// (`e` its current `chars` entry) given static sources `stripped` earlier in
/// layer 6.
pub(super) fn ce_reaches_slot(
    rd: &WardRead<'_>,
    ce_e: &CeEntry,
    p: &Part,
    si: usize,
    e: &ChEntry,
    stripped: &[u16],
) -> bool {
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
    let pf = (ce_e.record == NO_RECORD)
        .then(|| rd.prog.part_filter(ce_e.routine, ce_e.part))
        .flatten();
    let you = if ce_e.record == NO_RECORD {
        match static_scope(rd, ce_e, p, si, pf.is_some(), stripped) {
            ScopeCheck::Hit => return true,
            ScopeCheck::Miss => return false,
            ScopeCheck::Test(ctl) => ctl,
        }
    } else {
        rd.ce_recs
            .get(usize::from(ce_e.record))
            .map_or(0, |rec| rec.controller())
    };
    let live = rd
        .slots
        .get(si)
        .is_some_and(|s| s.status & status::PHASED_OUT == 0);
    if !live || (p.filter.types_any != 0 && chars::types(e) & p.filter.types_any == 0) {
        return false;
    }
    let ctl_ok = match p.filter.ctl {
        Rel::Any => true,
        Rel::You => e.controller() == you,
        Rel::Opponent => e.controller() != you,
    };
    ctl_ok && pf.is_none_or(|f| passes_part_filter(rd, ce_e, f, you, si, e))
}

/// Records every layer-6 static source slot hit by `Op::RemoveAll` entry `ce_e`
/// (evaluated against sources stripped before `ce_e`) into `stripped[..*ns]`.
fn record_stripped_l6_sources(
    rd: &WardRead<'_>,
    ce_e: &CeEntry,
    p: &Part,
    stripped: &mut [u16; 16],
    ns: &mut usize,
) {
    let prev_ns = *ns;
    for other in ce::entries(rd.v) {
        if other.layer != layer::L6 || other.record != NO_RECORD {
            continue;
        }
        let Some(src_si) = store::resolve(rd.slots, ObjRef::from_u32(other.src)).map(usize::from)
        else {
            continue;
        };
        let src_u16 = src_si as u16;
        if stripped.get(..*ns).unwrap_or(&[]).contains(&src_u16) {
            continue;
        }
        let Some(src_ch) = chars::get(rd.v, src_si) else {
            continue;
        };
        let prev = stripped.get(..prev_ns).unwrap_or(&[]);
        if ce_reaches_slot(rd, ce_e, p, src_si, &src_ch, prev)
            && let Some(dst) = stripped.get_mut(*ns)
        {
            *dst = src_u16;
            *ns += 1;
        }
    }
}

/// Phase 1 of [`collect_ward_triggers`] (CR 613.8a, 702.21a): the layer-6
/// strip set, from the `RemoveAll` entries alone and in walk order. An entry's
/// own strips are decided against the strips recorded before it, which is the
/// order the layer walk applies them in, so the set is complete before any
/// ward entry is replayed.
pub(super) fn strip_set(rd: &WardRead<'_>) -> ([u16; 16], usize) {
    let mut stripped = [0u16; 16];
    let mut ns = 0usize;
    for ce_e in ce::entries(rd.v) {
        if ce_e.layer != layer::L6 {
            continue;
        }
        let Some(p) = ce::part_of(rd.prog, ce_e.routine, ce_e.part) else {
            continue;
        };
        if p.op == CeOp::RemoveAll {
            record_stripped_l6_sources(rd, &ce_e, &p, &mut stripped, &mut ns);
        }
    }
    (stripped, ns)
}

/// Appends every live ward trigger for targeted opponent permanent `si` (`e`
/// its `chars` entry, already verified to have `kw::WARD`) by replaying
/// layer-6 entries in walk order (CR 613.1f, 613.7, 702.21a).
///
/// Two phases (CR 613.8a): the strip set a layer-6 `RemoveAll` builds is
/// complete before any ward entry is replayed, so an older `RemoveAll` a newer
/// one stripped never applies. A stripped static's source is skipped whole.
#[cold]
#[inline(never)]
fn collect_ward_triggers(
    rd: &WardRead<'_>,
    si: usize,
    e: &ChEntry,
    fire: &mut [(u8, u16); 16],
    nf: &mut usize,
) -> Result<(), StepError> {
    let mut wards = [0u16; 16];
    let mut nw = 0usize;
    if let Some(ab) = initial_ward(rd.prog, e)?
        && let Some(dst) = wards.get_mut(0)
    {
        *dst = ab;
        nw = 1;
    }
    let (stripped, ns) = strip_set(rd);
    let dead = stripped.get(..ns).unwrap_or(&[]);
    for ce_e in ce::entries(rd.v) {
        if ce_e.layer != layer::L6 {
            continue;
        }
        let Some(p) = ce::part_of(rd.prog, ce_e.routine, ce_e.part) else {
            continue;
        };
        // CR 613.8a: a stripped static never applies, whatever its op.
        if store::resolve(rd.slots, ObjRef::from_u32(ce_e.src)).is_some_and(|s| dead.contains(&s)) {
            continue;
        }
        match p.op {
            CeOp::RemoveAll => {
                if ce_reaches_slot(rd, &ce_e, &p, si, e, dead) {
                    nw = 0;
                }
            }
            CeOp::RemoveKeywords if p.arg & kw::WARD != 0 => {
                if ce_reaches_slot(rd, &ce_e, &p, si, e, dead) {
                    nw = 0;
                }
            }
            CeOp::AddKeywords if p.arg & kw::WARD != 0 => {
                let code = ((p.arg >> chars::WARD_ARG) & 0xFF) as u16;
                if code != 0
                    && ce_reaches_slot(rd, &ce_e, &p, si, e, dead)
                    && let Some(dst) = wards.get_mut(nw)
                {
                    *dst = WARD_BASE | code;
                    nw += 1;
                }
            }
            _ => {}
        }
    }
    let ctl = e.controller();
    for &ab in wards.get(..nw).unwrap_or(&[]) {
        if let Some(dst) = fire.get_mut(*nf) {
            *dst = (ctl, ab);
            *nf += 1;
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
                    spill: r.counter_spill,
                    links: r.links,
                    links_free: r.links_free,
                    ce_recs: r.ce,
                    locked: r.locked,
                    v: &v,
                    prog,
                    seats: r.seats,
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
