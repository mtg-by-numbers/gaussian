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

use self::l6_kw::{before_entry, reads_keywords};
use self::part_filter::{on_battlefield, passes_part_filter};
use crate::exec::pay::{PAY_SCALE, PAY_UNLESS, PAY_WARD};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx as OpCtx, Mode, Opcode};
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing};
use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, ce_scope, pend as pbit, pending_to_bytes, stack_word,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::{CeEntry, CeRecord, ChEntry};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::{Op as CeOp, Part, Rel, copy_val, face_down, layer};
use gx_view::ce::{self, NO_RECORD};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, Program, ViewId};

use super::TrigError;
use crate::control::{Ctx, GameStore, StepError};

mod combat;
mod instances;
mod pt_mod;
pub(crate) use combat::{any_entered_blocking, flanking_blocked, pend_entered_blocking};
pub use combat::{decayed_attacks, exalted_attacks_alone, pend_enlist};
pub(crate) use pt_mod::{resolve as resolve_pt_mod, resolve_enlist};
mod l6_kw;
mod part_filter;
mod ward_life;

/// Exalted trigger ability code (CR 702.83a), in the engine's reserved
/// `0x7C00..=0x7FFF` (D-1459-29): `stack_source` holds the lone attacking
/// creature's `ObjRef`. From the engine mark registry.
pub use crate::marks::routine::EXALTED_PUMP;

/// Flanking trigger ability code (CR 702.25a), in the reserved region:
/// `stack_source` holds the blocking creature's `ObjRef`. From the engine mark
/// registry.
pub use crate::marks::routine::FLANKING_DEBUFF;

/// Enlist trigger ability code (CR 702.154a): `stack_source` holds the
/// enlisting attacker's `ObjRef`, the event group's member the tapped creature.
pub use crate::marks::routine::ENLIST_PUMP;

/// Decayed trigger ability code (CR 702.147a): `stack_source` holds the
/// attacking creature's `ObjRef`. From the engine mark registry.
pub use crate::marks::routine::DECAYED_ATTACK;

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
/// [`WARD_BASE`]. With bit 7 set the low byte is instead an index into
/// `Program::ward_parts`: a cost of mana and other parts, or of other parts alone.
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
    if ability & (WARD_MASK | WARD_TABLE) == WARD_LIFE_BASE {
        return (ability & 0xFF) as u8;
    }
    0
}

/// Whether `ability` is one of this module's keyword triggered ability codes.
#[inline]
pub const fn is_keyword_trigger(ability: u16) -> bool {
    matches!(
        ability,
        EXALTED_PUMP | FLANKING_DEBUFF | DECAYED_ATTACK | ENLIST_PUMP
    ) || is_ward(ability)
}

/// Bit 7 of a ward code's low byte: the cost is an index into
/// `Program::ward_costs` (bits 0..7), not packed in the code.
const WARD_TABLE: u16 = 0x80;

/// The ability code of a granted ward whose compact code is `code` (CR 702.21a, 613.1f): life in the
/// codes from [`WARD_LIFE`](gx_view::chars::WARD_LIFE), else mana.
pub(super) fn granted_ward(code: u16) -> u16 {
    if code & 0xF0 != u16::from(gx_view::chars::WARD_LIFE) {
        return WARD_BASE | code;
    }
    // Engine point (CR 119.4): wrong, a granted ward that costs life costs as much generic mana.
    if gx_state::mutant::on("granted-life-ward-costs-mana") {
        return WARD_BASE | code & 0x0F;
    }
    WARD_LIFE_BASE | code & 0x0F
}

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
/// 0: PAY_COST r0, #PAY_WARD|PAY_UNLESS, #0   (ask controller of ctx.event_a to pay ward cost)
/// 1: PAY_COST r0, #PAY_WARD|16, #0  (pay ward cost if r0 == 1)
/// 2: JUMP_IF r0, #4        (if paid, skip counter)
/// 3: COUNTER ctx.event_a
/// 4: RET
/// ```
/// `ctx.source` is the warded permanent (CR 113.7); `ctx.event_a` is the
/// targeting spell or ability, the trigger's one-member event group.
const WARD_OPS: [Op; 5] = [
    Op::new(
        Opcode::PayCost,
        (Mode::Reg as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        0,
        PAY_WARD | PAY_UNLESS, // CR 702.21a, 118.12
        0,
    ),
    Op::new(
        Opcode::PayCost,
        (Mode::Reg as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        0,
        PAY_WARD | 16,
        0,
    ),
    Op::new(
        Opcode::JumpIf,
        (Mode::Reg as u8) | ((Mode::Imm as u8) << 2),
        0,
        4,
        0,
    ),
    Op::new(Opcode::Counter, Mode::Ctx as u8, OpCtx::EventA as u16, 0, 0),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// [`WARD_OPS`] for "ward - pay life equal to this creature's power" (CR 702.21a, 608.2h): the power is read
/// as the ability resolves, as it last was once the permanent left, and a power below 0 is 0 (CR 107.1b).
/// ```text
/// 0: GET r1, ctx.source, #power
/// 1: MAX r1, r1, #0
/// 2: PAY_COST r0, #PAY_WARD|PAY_UNLESS|PAY_SCALE|r1, #0
/// 3: PAY_COST r0, #PAY_WARD|PAY_SCALE|r1|16, #0
/// 4: JUMP_IF r0, #6
/// 5: COUNTER ctx.event_a
/// 6: RET
/// ```
const WARD_POWER_OPS: [Op; 7] = {
    let [ask, pay, _, counter, ret] = WARD_OPS;
    let scale = PAY_SCALE | 1 << 8;
    let imm = (Mode::Imm as u8) << 4;
    [
        Op::new(
            Opcode::Get,
            (Mode::Reg as u8) | ((Mode::Ctx as u8) << 2) | imm,
            1,
            OpCtx::Source as u16,
            gx_prog::filter::prop::POWER as u16,
        ),
        Op::new(
            Opcode::Max,
            (Mode::Reg as u8) | ((Mode::Reg as u8) << 2) | imm,
            1,
            1,
            0,
        ),
        Op {
            b: ask.b | scale,
            ..ask
        },
        Op {
            b: pay.b | scale,
            ..pay
        },
        Op::new(
            Opcode::JumpIf,
            (Mode::Reg as u8) | ((Mode::Imm as u8) << 2),
            0,
            6,
            0,
        ),
        counter,
        ret,
    ]
};

/// Empty routine for a synthetic ward cost-only ability.
const WARD_COST_OPS: [Op; 1] = [Op::new(Opcode::Ret, 0, 0, 0, 0)];

/// The `Spell` view for a resolving Ward trigger (CR 702.21a).
pub fn ward_spell(prog: &dyn Program, ability: u16) -> Spell<'static> {
    let reads = |l: &gx_prog::spell::Leg| l.kind == gx_prog::spell_legs::LIFE_VALUE;
    // Engine point (CR 702.21a): wrong, a ward that costs life equal to a power costs none.
    let of_power = ability & (WARD_MASK | WARD_TABLE) == WARD_LIFE_BASE | WARD_TABLE
        && ward_cost_ability(prog, ability).is_some_and(|ab| ab.costs.iter().any(reads))
        && !gx_state::mutant::on("ward-of-power-costs-nothing");
    let (ops, regs): (&[Op], _) = if of_power {
        (&WARD_POWER_OPS, 2)
    } else {
        (&WARD_OPS, 1)
    };
    Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops,
        consts: &[],
        regs,
        timing: Timing::Instant,
        routine: ability,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    }
}

/// Synthetic cost-only `Ability` for paying Ward cost `key` (CR 702.21a).
/// A life ward's cost is one `leg::LIFE` leg of N life (CR 119.4); a mana
/// ward's is its [`Pips`]; a ward of more parts has both from the program.
pub fn ward_cost_ability(prog: &dyn Program, key: u16) -> Option<Ability<'_>> {
    if !is_ward(key) {
        return None;
    }
    let (cost, costs) = if key & (WARD_MASK | WARD_TABLE) == WARD_LIFE_BASE | WARD_TABLE {
        prog.ward_parts((key & 0x7F) as u8)?
    } else {
        (ward_pips(prog, key), ward_life::legs(ward_life_n(key)))
    };
    Some(Ability {
        any_player: false,
        cost,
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
            x: 0,
            divide: 0,
            gift: false,
        },
        costs,
        identity: 0,
        zone: 0,
    })
}

/// Emits one pending keyword trigger row. `source` is the object with the
/// keyword (CR 113.7, 603.3a); a nonzero `subject` is the object the trigger
/// affects (exalted's attacker, flanking's blocker, ward's targeting spell or
/// ability), carried as a one-member event group (`pend::GROUP`, as
/// `link::pend_named` lays it out) that the stack object holds through
/// `TriggerPut` and its routine reads as `ctx.event_a`.
fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    controller: u8,
    (source, subject): (u32, u32),
    ability: u16,
    batch: u16,
) -> Result<(), TrigError> {
    let p = Pending {
        source,
        subject,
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
    let mut w = [0u16; TRIG_RECORD_WORDS + 3];
    if let Some(head) = w.get_mut(..TRIG_RECORD_WORDS) {
        bytes_to_words(&pending_to_bytes(&p), head);
    }
    let (ev, n) = if subject == 0 {
        (Event::new(K::TriggerPend, batch), TRIG_RECORD_WORDS)
    } else {
        if let Some(tail) = w.get_mut(TRIG_RECORD_WORDS..) {
            tail.copy_from_slice(&[1, subject as u16, (subject >> 16) as u16]);
        }
        let ev = Event::new(K::TriggerPend, batch).with_cause(pbit::GROUP);
        (ev, TRIG_RECORD_WORDS + 3)
    };
    emit::<J, L, G>(g, d, log, &ev, w.get(..n).ok_or(TrigError::Full)?)?;
    Ok(())
}

// The combat keyword triggers live in the [`combat`] child module
// ([`exalted_attacks_alone`], [`pend_flanking`], CR 702.83a, 702.25a);
// [`pend`] and the ability codes below are shared with them.

/// The ward trigger codes of `chars` entry `e` before layer 6 (CR 702.21a, 701.58a, 702.168b), put in `out`; how
/// many: cloaked and disguised face-down permanents start with ward `{2}`, any other with that of each face with
/// printed `kw::WARD`, of which a merged permanent has several (CR 702.140e).
pub(super) fn initial_wards(
    prog: &dyn Program,
    patches: &[Patch],
    e: &ChEntry,
    out: &mut [u16],
) -> Result<usize, StepError> {
    let face = copy_val::face(e.copy);
    let mut n = 0;
    let mut put = |code: Option<u16>| -> Result<(), StepError> {
        let dst = out.get_mut(n).zip(code);
        let (dst, code) = dst.ok_or_else(|| super::step_error(TrigError::Full))?;
        (*dst, n) = (code, n + 1);
        Ok(())
    };
    if face & copy_val::PROFILE != 0 {
        let profile = face & !copy_val::PROFILE;
        if profile == face_down::CLOAK || profile == face_down::DISGUISE {
            let mut p = [0u8; 8];
            if let Some(g) = p.get_mut(GENERIC) {
                *g = 2;
            }
            put(encode_ward(prog, p))?;
        }
        return Ok(n);
    }
    for (card, face) in chars::value_faces(prog, patches, e.copy) {
        if prog.face(card, face).keywords & kw::WARD == 0 {
            continue;
        }
        // CR 702.21a, 119.4: "ward - pay N life" carries N, not a mana cost.
        let life = prog.ward_life(card, face);
        put(if matches!(life, 1..=15 | 0x80..) {
            Some(WARD_LIFE_BASE | u16::from(life))
        } else {
            encode_ward(prog, prog.ward_cost(card, face))
        })?;
    }
    Ok(n)
}

/// Borrowed store and derived views for the keyword-instance reader
/// ([`instances`]), which replays a layer-6 entry against one object.
pub(crate) struct WardRead<'a> {
    /// The store's regions, whole: a static's condition may read any of them (CR 611.3a).
    pub(crate) facts: gx_view::derive::Facts<'a>,
    /// The store's slot records.
    pub(crate) slots: &'a [Slot],
    /// The counter spill pool: keyword counters (CR 122.1b) live there.
    pub(crate) spill: &'a [gx_state::store::d01_store_identity_zones::CounterCell],
    /// What a chosen-type or chosen-colour filter atom reads the source's
    /// entry choice from (CR 607.2, 607.5a).
    pub(crate) choices: gx_view::chars::chosen::Choices<'a>,
    pub(crate) ce_recs: &'a [CeRecord],
    pub(crate) locked: &'a [u32],
    pub(crate) v: &'a gx_view::derive::View<'a>,
    pub(crate) prog: &'a dyn Program,
}

impl<'a> WardRead<'a> {
    /// The reader over `facts` and the committed views `v` of them.
    pub(crate) fn new(
        facts: gx_view::derive::Facts<'a>,
        v: &'a gx_view::derive::View<'a>,
        prog: &'a dyn Program,
    ) -> Self {
        Self {
            slots: facts.slots,
            spill: facts.counter_spill,
            choices: (&facts).into(),
            ce_recs: facts.ce,
            locked: facts.locked,
            facts,
            v,
            prog,
        }
    }
}

/// Whether multi-part static `ce_e` already started in a layer before layer 6
/// (CR 613.6).
pub(super) fn started_before_l6(rd: &WardRead<'_>, ce_e: &CeEntry) -> bool {
    ce_e.flags & ce::flag::MULTI != 0
        && ce::entries(rd.v).any(|o| o.effect == ce_e.effect && o.layer < layer::L6)
}

/// Result of resolving a static entry's source and attachment/self/other
/// scope tests against target slot `si`.
enum ScopeCheck {
    Hit,
    Miss,
    Test(u8),
}

/// Whether the condition of static `e` holds, asked of the one reader of a static's condition over the
/// committed views: a static whose condition fails gives nothing and takes nothing (CR 611.3a).
fn works(rd: &WardRead<'_>, e: &CeEntry) -> bool {
    e.reserve == 0
        || chars::entered::exists(&rd.facts, rd.prog, rd.v, e)
        // Engine point (CR 611.3a, wrong): the condition is not asked.
        || gx_state::mutant::on("keyword-count-skips-a-condition")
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
    if !works(rd, ce_e) {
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
/// (`e` its current `chars` entry, `kws` its keyword set as layer 6 stands at
/// `ce_e`) given static sources `stripped` earlier in layer 6. The keyword
/// instance reader's replay uses this; ward and toxic read the real walk
/// ([`super::layer6`]).
pub(crate) fn ce_reaches_slot(
    rd: &WardRead<'_>,
    ce_e: &CeEntry,
    p: &Part,
    si: usize,
    e: &ChEntry,
    stripped: &[u16],
    kws: u64,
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
    if !live
        || !on_battlefield(e)
        || (p.filter.types_any != 0 && chars::types(e) & p.filter.types_any == 0)
    {
        return false;
    }
    let ctl_ok = match p.filter.ctl {
        Rel::Any => true,
        Rel::You => e.controller() == you,
        Rel::Opponent => e.controller() != you,
    };
    ctl_ok && pf.is_none_or(|f| passes_part_filter(rd, ce_e, f, you, si, e, kws))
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
    // CR 613.1f: `ce_e`'s filter reads each source's keyword set as layer 6
    // stands at `ce_e`, which only matters when the filter reads keywords.
    let by_kw = reads_keywords(rd, ce_e);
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
        let kws = if by_kw {
            before_entry(rd, ce_e, src_si, &src_ch, prev)
        } else {
            0
        };
        if ce_reaches_slot(rd, ce_e, p, src_si, &src_ch, prev, kws)
            && let Some(dst) = stripped.get_mut(*ns)
        {
            *dst = src_u16;
            *ns += 1;
        }
    }
}

/// Phase 1 of the keyword-instance replay (CR 613.8a): the layer-6 strip set,
/// from the `RemoveAll` entries alone and in walk order. An entry's own strips
/// are decided against the strips recorded before it, which is the order the
/// layer walk applies them in, so the set is complete before any grant is
/// replayed.
pub(crate) fn strip_set(rd: &WardRead<'_>) -> ([u16; 16], usize) {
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

/// CR 702.21a, 603.2f: when stack object `stack_obj` controlled by `caster`
/// becomes cast/activated/placed with targets, pends one Ward trigger for each
/// distinct opponent-controlled permanent with `kw::WARD` among its targets.
#[inline(never)]
pub fn ward_on_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    let run = {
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
    if run.1 > stack_word::MAX_RUN {
        return ward_on_many(cx, stack_obj, caster, run);
    }
    ward_on_run::<{ stack_word::MAX_RUN }, J, L, G, C>(cx, stack_obj, caster, run)
}

/// [`ward_on_targets`] for a run past [`stack_word::MAX_RUN`] entries (CR 601.2c).
#[cold]
#[inline(never)]
fn ward_on_many<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
    run: (usize, usize),
) -> Result<(), StepError> {
    ward_on_run::<{ stack_word::MAX_TARGETS }, J, L, G, C>(cx, stack_obj, caster, run)
}

/// [`ward_on_targets`] for the targets run `(first, count)`, of at most `N` entries.
#[inline]
fn ward_on_run<const N: usize, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
    (first, count): (usize, usize),
) -> Result<(), StepError> {
    let mut tgts = [0u32; N];
    let mut nt = 0usize;
    {
        let r = cx.g.regions();
        for i in 0..count {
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
    ward_on::<N, J, L, G, C>(cx, stack_obj, caster, tgts.get(..nt).unwrap_or(&[]))
}

/// [`ward_on_targets`] for the distinct objects `tgts`, at most `N` of them,
/// that become targets of `stack_obj` now.
#[inline]
pub(super) fn ward_on<
    const N: usize,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
    tgts: &[u32],
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    // The targets whose final entry has ward and is an opponent's: the trace
    // runs for those alone (one full walk each, #1577).
    let mut slots = [(0usize, 0u32); N];
    let mut ns = 0usize;
    {
        let r = cx.g.regions();
        let bf = zone::battlefield(r.n);
        let v = cx.d.view();
        for &t in tgts {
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
                && let Some(dst) = slots.get_mut(ns)
            {
                *dst = (si, t);
                ns += 1;
            }
        }
    }
    let mut batch = None;
    for &(si, obj) in slots.get(..ns).unwrap_or(&[]) {
        let Some(e) = chars::get(&cx.d.view(), si) else {
            continue;
        };
        // CR 101.2, 603.2: a permanent can say that the ward abilities of others don't trigger. Engine point: they do.
        if !gx_state::mutant::on("silenced-ward-triggers")
            && crate::control::player_rules::names_object(
                cx.env.derive.prog,
                cx.g,
                &cx.d.view(),
                gx_prog::player_rule::kind::NO_WARD_TRIGGERS,
                si,
            )
        {
            continue;
        }
        // The layer-6 steps of the real `chars` walk (CR 613.1f, 613.6, 613.8a):
        // the trace holds the characteristics the walk had when each entry
        // applied, so no replay of the entries is needed (#1577, #1578). One
        // target's codes are pended before the next target is read: a list
        // shared by all of them was full at the seventeenth warded target.
        let (prog, work) = (&cx.env.derive.prog, &mut cx.env.derive.work);
        let (wards, n) = super::layer6::ward_codes(&*cx.g, cx.d, prog, work, si, &e)?;
        pend_wards(
            cx,
            &mut batch,
            (e.controller(), obj),
            wards.get(..n).unwrap_or(&[]),
            stack_obj,
        )?;
    }
    Ok(())
}

/// Pends the ward triggers `codes` of warded permanent `obj`, controlled by
/// `ctl`, in the one batch of its spell or ability (`batch`, taken at the first;
/// CR 113.7, 702.21a): each one's source is the warded permanent, and targeting
/// stack object `stack_obj`, which the trigger counters, rides as its subject
/// (`ctx.event_a`).
#[cold]
#[inline(never)]
fn pend_wards<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    batch: &mut Option<u16>,
    (ctl, obj): (u8, u32),
    codes: &[u16],
    stack_obj: ObjRef,
) -> Result<(), StepError> {
    // CR 603.2d: each ward as often as it triggers.
    let ev = Event::new(K::Act, 0).with_a(obj);
    let times = super::again::times(cx.g, &*cx.d, cx.env.derive.prog, obj, &ev);
    for &ab in codes {
        let b = match *batch {
            Some(b) => b,
            None => *batch.insert(cx.batch()?),
        };
        for _ in 0..times {
            pend::<J, L, G>(cx.g, cx.d, cx.log, ctl, (obj, stack_obj.to_u32()), ab, b)
                .map_err(super::step_error)?;
        }
    }
    Ok(())
}
