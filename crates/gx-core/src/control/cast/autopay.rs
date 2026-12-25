//! `gx-core::control::cast::autopay`: automatic payment, a game option
//! (CR 601.2g, 601.2h, 605.3a, 106.4).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! With the seat header's `autopay` bit set (`GameSetup`, chosen at setup by
//! `game::Options`), the `Cast` frame's mana window is not posed when the
//! engine's one rule pays the locked total from mechanical sources: the
//! frame activates the rule's lowest-slot source through `activate::begin`,
//! exactly as an answer to the window would, and opens the window again
//! when that ability's frame pops; once the pool pays, it pays (601.2h).
//!
//! The rule, run on the state at each opening:
//!
//! 1. A **mechanical** mana ability is one with the 605.1a bit, a `{T}`
//!    cost and no other cost, no target, and an effect of `ADD_MANA` ops
//!    whose amounts are constant or counted from the board (the units the
//!    ability adds if it resolves now, CR 106.4, 605.3b; a count of none adds
//!    none, CR 106.5, so such a source is not mechanical then). Every other
//!    mana ability (a mana cost, a side effect, an amount the board does not
//!    fix) is never chosen by the rule.
//! 2. Among all subsets of ready mechanical sources whose mana, together
//!    with the pool, pays the locked total, choose the subset smallest by,
//!    in order:
//!    (a) fewest creature sources (Layer-4-aware types from `chars`);
//!    (b) fewest sources in total;
//!    (c) the ascending list of their slots, compared element by element,
//!    lowest first ([`plan::best`], bounded by [`plan::MAX_CANDS`]
//!    candidates and [`plan::MAX_NODES`] search nodes).
//!    Activate the lowest-slot source of the chosen set (each source is
//!    chosen at most once, one `{T}`): at the next opening its mana is in
//!    the pool and the optimal subset is the same set minus that source.
//!    The search covers flexible sources too, so it runs first whether or
//!    not the program has any (D-XPAR1). When the candidate cap, node
//!    budget, or a non-uniform multi-ability source makes the bounded
//!    search return `None`, fall back: first the flexible step (when the
//!    program has flexible sources), then the greedy loop (fewest types,
//!    ties by lowest slot, coloured pips W, U, B, R, G, C first, then
//!    generic and snow).
//! 3. When no source is left to choose and the rest (the free sources, those
//!    whose cost the seat decides) cannot pay alone (#6520), a mana ability
//!    whose only extra cost is its own sacrifice (a life payment first), with
//!    constant `ADD_MANA` ops only (rule 1's op check), is activated if the
//!    pool, the other sources and what it adds pay the total (lowest slot, then
//!    lowest index), else if the total stays payable by them and its type is
//!    one the remaining cost needs; else rule 4.
//!    Where another source could tap the source the cost gives up, the step of rules 3 to 5
//!    gives way to one of the payment judge's plan once nothing pays after it
//!    (`activate::given_step`).
//!    Any other step of rules 3 to 5 after which nothing surely pays gives way to the judge's plan
//!    (`activate::judged_instead`).
//! 4. A mana ability that costs mana (`activate::filter`), when the supply
//!    holds one: the plain sources that pay its cost are activated first, then
//!    the ability, so the total stays payable at each step.
//! 5. A mana ability whose cost gives up another object it chooses
//!    (`activate::chosen`): the rule's pick pays that cost, never a decision;
//!    else a mana ability whose only cost past `{T}` taps other permanents
//!    (`activate::tapping`): the mechanical sources the rest of the total
//!    needs go first, then the ability, whose tap is the player's decision, not
//!    the rule's; else the window is posed as without the option, but
//! 6. never with one entry only, a source of rule 1's shape: it is taken ([`lone`]).
//!
//! While an activation's cost has a tap leg to pay after the mana, the plan and
//! every step leave the leg enough permanents ([`tap_cost`]).
//!
//! The rule reads only the store, so the same state gives the same plan. After a
//! tap that moved nothing else the rest of the plan is followed, not searched for
//! again (`kept`).

use gx_prog::spell::Ability;
use gx_state::event::{mana as unit, verify};

use super::*;
use crate::control::activate::{self as act_, Bar, SLOT_WORDS};
use crate::cost::{PipCost, WidePips};

mod bounded;
pub(crate) mod kept;
pub(crate) mod lone;
pub mod plan;
mod tap_cost;
mod tap_last;

/// Per-game options chosen at setup and kept in the store (the seat
/// header's `flags`, written by `GameSetup`), so replays and blobs carry
/// them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Automatic payment (05 "Automatic payment"): the engine pays a cast's
    /// mana by its one documented rule instead of posing the mana window,
    /// whenever that rule's sources pay; off by default.
    pub autopay: bool,
}

impl Options {
    /// Every option off.
    pub const DEFAULT: Self = Self { autopay: false };
}

/// What the mana window does under automatic payment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auto {
    /// The pool pays the locked total: pay (601.2h).
    Pay,
    /// Activate ability `.1` of the permanent in slot `.0` (605.3a).
    Activate(u16, u8),
    /// The rule does not pay: pose the window.
    Ask,
}

/// Whether the game was set up with automatic payment (the seat header's
/// `flags` bit 2, 13-seat-header.toml).
pub fn autopay_on<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    g.regions()
        .header
        .seat_fields
        .get(offset_of!(SeatHeader, flags))
        .is_some_and(|&f| f & verify::AUTOPAY != 0)
}

/// The mana types (bit t for type t) a mechanical mana ability adds; 0
/// when `ab` is not mechanical (see the module doc, rule 1).
pub fn mechanical(ab: &Ability<'_>) -> u8 {
    mechanical_admit(ab, 0)
}

/// Like [`mechanical`], admitting mana units permitted by `admit` (CR 106.6).
pub fn mechanical_admit(ab: &Ability<'_>, admit: u128) -> u8 {
    if !rule_one_shape(ab) {
        return 0;
    }
    pure_ops_admit(ab, admit)
}

/// Rule 1's shape: the 605.1a bit, `{T}` and no other cost.
fn rule_one_shape(ab: &Ability<'_>) -> bool {
    use gx_prog::spell::leg;
    // Rule 1: `{T}` and no other cost, so no life, sacrifice or discard part. An "activate
    // only if you control ..." leg (`REQUIRES_CONTROL`) is a restriction checked by `ready`,
    // not a cost (CR 602.1b, 605.1a).
    ab.mana
        && ab.tap
        && ab.cost == [0; 8]
        && ab.costs.iter().all(|l| {
            matches!(
                l.kind,
                leg::REQUIRES_CONTROL | gx_prog::spell_legs::REQUIRES_OPPONENT
            )
        })
}

/// Whether another permanent's tap leaves [`mechanical_now`]'s answer for `ab`
/// as it is: false when a condition on what the seat controls, or the filter an
/// amount is counted with, tests the tapped bit (the filter's own read-set).
fn is_steady(ab: &Ability<'_>) -> bool {
    use gx_prog::filter::Filter;
    use gx_prog::op::spec::facet;
    use gx_prog::op::{Arg, Instr, Opcode};
    let steady = |f: &Filter| f.self_reads & facet::TAPPED == 0;
    let counts = |op: &gx_prog::op::d02_ir_program_filters::Op| {
        let Ok(ins) = Instr::decode(*op) else {
            return false;
        };
        let Some(&Arg::Imm(k)) = ins.args.get(1) else {
            return false;
        };
        (ab.effect.consts.get(usize::from(k)..))
            .and_then(Filter::decode)
            .is_some_and(|f| steady(&f))
    };
    !rule_one_shape(ab)
        || (ab.costs.iter().all(|l| steady(&l.filter))
            && (ab.effect.ops.iter())
                .all(|op| !(op.is(Opcode::Count) || op.is(Opcode::ForEachObj)) || counts(op)))
}

/// [`mechanical_admit`], and also an ability whose `ADD_MANA` amount is
/// counted from the board (CR 106.4, 605.3b): the types it adds if it
/// resolves now, read as the mana potential reads them. An ability adding
/// nothing now (a count of none, CR 106.5) or whose amount the walk cannot
/// read is not mechanical.
fn mechanical_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
    slot: u16,
    admit: u128,
) -> u8 {
    use gx_prog::op::{Instr, Opcode};
    let pure = mechanical_admit(ab, admit);
    if pure != 0 || !rule_one_shape(ab) || !ab.effect.targets.is_empty() {
        return pure;
    }
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    let (mut types, mut pc) = (0u8, 0usize);
    while let Some(&op) = ops.get(pc) {
        let Ok(ins) = Instr::decode(op) else {
            return 0;
        };
        pc += 1;
        let w = match ins.op {
            Opcode::Ret
            | Opcode::Load
            | Opcode::Count
            | Opcode::Add
            | Opcode::Sub
            | Opcode::Mul
            | Opcode::Min
            | Opcode::Max
            | Opcode::CountCounters
            | Opcode::Get => continue,
            // A pure fold loop (a greatest or a total over a set) adds no
            // mana itself; the walk reads what it leaves (CR 106.4, 208.1).
            Opcode::ForEachObj => match act_::fold_end(ops, pc - 1) {
                Some(end) => {
                    pc = end;
                    continue;
                }
                None => return 0,
            },
            Opcode::AddMana => act_::yield_of(op, consts)
                .or_else(|| act_::counted_yield(cx, ops, consts, seat, Some(slot), pc - 1)),
            _ => None,
        };
        let Some(w) = w else {
            return 0;
        };
        let k = unit::key_of(w);
        if (w >> 16) & 0xff == 0
            || usize::from(unit::ty(k)) >= unit::TYPES
            || !mana::admits(admit, k)
        {
            return 0;
        }
        types |= 1 << unit::ty(k);
    }
    types
}

/// The mana types (bit t for type t) `ab` adds when its effect is constant
/// `ADD_MANA` ops only with no target; 0 otherwise (rule 1's op check).
pub fn pure_ops(ab: &Ability<'_>) -> u8 {
    pure_ops_admit(ab, 0)
}

/// Like [`pure_ops`], returning 0 if any constant `ADD_MANA` word carries a
/// restriction class not admitted by `admit` (CR 106.6).
pub fn pure_ops_admit(ab: &Ability<'_>, admit: u128) -> u8 {
    use gx_prog::op::{Instr, Opcode};
    if !ab.effect.targets.is_empty() {
        return 0;
    }
    let mut types = 0u8;
    for &op in ab.effect.ops {
        if let Some(w) = act_::yield_of(op, ab.effect.consts) {
            let k = unit::key_of(w);
            let t = unit::ty(k);
            if (w >> 16) & 0xff == 0 || usize::from(t) >= unit::TYPES || !mana::admits(admit, k) {
                return 0;
            }
            types |= 1 << t;
        } else if Instr::decode(op).map_or(true, |i| i.op != Opcode::Ret) {
            return 0;
        }
    }
    types
}

/// Whether adding a unit of one of the types in `mask` to `cells` helps pay `pips`: when some
/// type has fewer admitted units than pips, only such a type does; else any (generic pips).
pub fn useful(cells: &[u32; unit::CELLS], pips: &impl PipCost, mask: u8, admit: u128) -> bool {
    let pips = pips.wide();
    let short = |t: u8| {
        let have: u32 = cells
            .iter()
            .filter(|&&c| {
                let k = unit::key_of(c);
                mana::admits(admit, k) && unit::ty(k) == t
            })
            .map(|&c| u32::from(unit::count(c)))
            .sum();
        pips.typed
            .get(t as usize)
            .is_some_and(|&n| u32::from(n) > have)
    };
    let any = (0..unit::TYPES as u8).any(short);
    (0..unit::TYPES as u8).any(|t| mask & (1 << t) != 0 && (!any || short(t)))
}

/// The source the rule chooses among the untaken slots of `mine`: the
/// fewest types, then the lowest slot; with `want`, only a source with a
/// mechanical ability adding that type; with `want_snow`, only a snow source.
/// Returns (slot, ability index).
fn pick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mine: &[u32; SLOT_WORDS],
    taken: &[u32; SLOT_WORDS],
    want: Option<u8>,
    want_snow: bool,
    admit: u128,
) -> Result<Option<(u16, u8)>, StepError> {
    let prog = cx.env.derive.prog;
    let mut best: Option<(u32, u16, u8)> = None;
    for slot in act_::bits(mine) {
        let gone = taken
            .get(usize::from(slot) / 32)
            .is_some_and(|w| w & (1 << (slot % 32)) != 0);
        if gone || (want_snow && !mana::slot_is_snow(&*cx.d, slot)) {
            continue;
        }
        let (mut all, mut first) = (0u8, None);
        let mut want_mask = act_::mana_mask(cx, slot)?;
        while want_mask != 0 {
            let i = want_mask.trailing_zeros() as u8;
            want_mask &= want_mask - 1;
            let Some(ab) = act_::ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            let m = mechanical_now(cx, &ab, seat, slot, admit);
            if m == 0 || !act_::try_ready(cx, seat, slot, &ab, true)? {
                continue;
            }
            all |= m;
            if first.is_none() && want.is_none_or(|t| m & (1 << t) != 0) {
                first = Some(i);
            }
        }
        if let Some(i) = first
            && best.is_none_or(|(n, _, _)| all.count_ones() < n)
        {
            best = Some((all.count_ones(), slot, i));
        }
    }
    Ok(best.map(|(_, s, i)| (s, i)))
}

/// The first coloured type whose pips outnumber its admitted units in `cells`.
fn short_colour(cells: &[u32; unit::CELLS], pips: &WidePips, admit: u128) -> Option<u8> {
    (0..unit::TYPES as u8).find(|&t| {
        let have: u32 = cells
            .iter()
            .filter(|&&c| {
                let k = unit::key_of(c);
                mana::admits(admit, k) && unit::ty(k) == t
            })
            .map(|&c| u32::from(unit::count(c)))
            .sum();
        pips.typed
            .get(t as usize)
            .is_some_and(|&n| u32::from(n) > have)
    })
}

/// Whether `{S}` pips outnumber the admitted snow units in `cells`.
fn short_snow(cells: &[u32; unit::CELLS], pips: &WidePips, admit: u128) -> bool {
    let need = u32::from(pips.typed.get(gx_prog::spell::SNOW).copied().unwrap_or(0));
    if need == 0 {
        return false;
    }
    let have: u32 = cells
        .iter()
        .filter(|&&c| {
            let k = unit::key_of(c);
            mana::admits(admit, k) && unit::attr(k) & unit::SNOW != 0
        })
        .map(|&c| u32::from(unit::count(c)))
        .sum();
    need > have
}

/// Adds what ability `i` of the permanent in `slot` makes to `cells`.
fn add_yield<G: EmitStore, D: gx_view::derive::Buffer + ?Sized>(
    (g, d): (&mut G, &D),
    prog: &dyn gx_view::derive::Program,
    slot: u16,
    i: u8,
    cells: &mut [u32; unit::CELLS],
) {
    if let Some(ab) = act_::ability_of(g, d, prog, slot, i) {
        let snow = mana::slot_is_snow(d, slot);
        for &op in ab.effect.ops {
            if let Some(w) = act_::yield_of(op, ab.effect.consts) {
                mana::merge(cells, mana::with_snow(w, snow));
            }
        }
    }
}

/// Flexible mechanical sources (05 "Mana potential"): per unit of the
/// supply's `flex`, its slot and, per type, its lowest-index mechanical
/// ability adding that type. Stack arrays, no allocation (D2).
struct FlexAt {
    slot: [u16; mana::FLEX],
    abil: [[u8; unit::TYPES]; mana::FLEX],
}

/// One source's mechanical abilities: the type mask, per type the first
/// ability adding it and the key of the unit it adds, the first ability, and
/// whether it has more than one ready mechanical ability. `steady` is whether
/// another permanent's tap leaves all this as it is ([`is_steady`]).
struct Mech {
    mask: u8,
    abil: [u8; unit::TYPES],
    keys: [u16; unit::TYPES],
    units: bool,
    first: Option<u8>,
    multi: bool,
    steady: bool,
}

impl Mech {
    const EMPTY: Self = Self {
        mask: 0,
        abil: [u8::MAX; unit::TYPES],
        keys: [0; unit::TYPES],
        units: true,
        first: None,
        multi: false,
        steady: true,
    };

    /// One unit per distinct restriction key (class and attributes), masked to
    /// the types it adds (05 "Mana potential", CR 106.6): a source whose
    /// abilities share one key is one unit with every type in its mask, one
    /// admitted under two classes has a bucket per class. Writes the buckets
    /// into `out` and returns how many.
    fn buckets(&self, out: &mut [(u16, u8); unit::TYPES]) -> usize {
        if self.units && self.mask.count_ones() >= 2 {
            act_::buckets(self.mask, &self.keys, out)
        } else {
            0
        }
    }
}

/// Non-fallible wrapper retained for `plan::collect_admit` (owned by `I1459d`);
/// [`try_canonical_step`] pulls `SbaCand` and `Chars` before calling `plan`.
fn mech_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    admit: u128,
    memo: &mut plan::MechMemo,
) -> Mech {
    try_mech_with(cx, seat, slot, admit, Some(memo)).unwrap_or(Mech::EMPTY)
}

fn try_mech<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    admit: u128,
) -> Result<Mech, StepError> {
    try_mech_with(cx, seat, slot, admit, None)
}

fn try_mech_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    admit: u128,
    mut memo: Option<&mut plan::MechMemo>,
) -> Result<Mech, StepError> {
    let snow = mana::slot_is_snow(&*cx.d, slot);
    let mut m = Mech::EMPTY;
    let mut want = act_::mana_mask(cx, slot)?;
    let (at, pre_ok) = plan::slot_face(cx, slot);
    let (card, face) = at.unwrap_or((0, u8::MAX));
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        if pre_ok && let Some(w) = memo.as_deref().and_then(|mm| mm.get(card, face, i)) {
            plan::apply_plain_unit(cx, &mut m, (slot, i, w, snow, admit));
            continue;
        }
        let Some((ab, own)) = plan::ability_at(cx, at, pre_ok, slot, i) else {
            break;
        };
        if pre_ok
            && own
            && let Some(mm) = memo.as_deref_mut()
            && let Some(w) = plan::plain_pure_one_unit(cx.env.derive.prog, &ab)
        {
            mm.note(card, face, i, w);
            plan::apply_plain_unit(cx, &mut m, (slot, i, w, snow, admit));
            continue;
        }
        m.steady &= is_steady(&ab);
        if mechanical_now(cx, &ab, seat, slot, admit) == 0
            || !act_::try_ready(cx, seat, slot, &ab, true)?
        {
            continue;
        }
        plan::record_ability(&mut m, i, act_::one_unit(cx, &ab, seat, snow));
    }
    Ok(m)
}

/// The flexible step of the rule (05 "Automatic payment"), run only when
/// the program has flexible sources: the pool, every other mechanical
/// source's first ability as fixed units and every flexible source of one
/// restriction class as one unit go into one exact matching (a source that
/// adds units under several classes taps once, CR 605.3a, so it counts by its
/// first ability). When the seat controls no flexible
/// source, returns `(None, flex)` so the greedy step runs unchanged. When
/// the matching pays and assigns a flexible unit, activate the lowest-slot
/// such source with the ability adding the type it was assigned: the tapped
/// mana is in the pool at the next opening, so the matching still pays, and
/// no source is tapped for a type the plan did not assign. When it cannot
/// pay, fall back to the greedy step over all sources if an untried
/// multi-ability source exists, else ask. On a match that assigns no
/// flexible unit, returns the flexible sources too, which the greedy step
/// then leaves alone.
fn flex_step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    cells: [u32; unit::CELLS],
    (reserved, out): (Option<u16>, Option<&[u32; SLOT_WORDS]>),
    admit: u128,
) -> Result<(Option<Auto>, [u32; SLOT_WORDS]), StepError> {
    let prog = cx.env.derive.prog;
    let mut mine = act_::try_controlled(cx, seat, true)?;
    for (w, &o) in mine.iter_mut().zip(out.into_iter().flatten()) {
        *w &= !o;
    }
    let mut s = mana::Supply::of(cells);
    let mut at = FlexAt {
        slot: [0; mana::FLEX],
        abil: [[u8::MAX; unit::TYPES]; mana::FLEX],
    };
    let mut flex = [0u32; SLOT_WORDS];
    let mut untried = false;
    for slot in act_::bits(&mine).filter(|&slot| reserved != Some(slot)) {
        let m = try_mech(cx, seat, slot, admit)?;
        let mut bk = [(0u16, 0u8); unit::TYPES];
        let mut was = [0u8; unit::TYPES];
        let n = m.buckets(&mut bk);
        // A source admitted under several classes taps once for one unit
        // (CR 605.3a), which the matching cannot name: it is read by its
        // first ability, as a source with no single unit is.
        let pushed = n == 1
            && bk
                .get(..n)
                .is_some_and(|b| s.flex.push_buckets_at(b, &mut was));
        if pushed {
            // One flexible unit per restriction key, each naming this source
            // and, per type, the ability that adds it.
            for &b in was.iter().take(n) {
                if let (Some(sl), Some(ab)) = (
                    at.slot.get_mut(usize::from(b)),
                    at.abil.get_mut(usize::from(b)),
                ) {
                    *sl = slot;
                    *ab = m.abil;
                }
            }
            if let Some(w) = flex.get_mut(usize::from(slot) / 32) {
                *w |= 1 << (slot % 32);
            }
        } else if let Some(i) = m.first {
            untried |= m.multi;
            add_yield((cx.g, &*cx.d), prog, slot, i, &mut s.cells);
        }
    }
    if s.flex.len == 0 {
        return Ok((None, flex));
    }
    let Some((_, ty)) = mana::plan_flex(&s, pips, admit) else {
        return Ok(if untried {
            (None, [0u32; SLOT_WORDS])
        } else {
            (Some(Auto::Ask), flex)
        });
    };
    let pick = ty
        .iter()
        .zip(at.slot.iter().zip(&at.abil))
        .take(usize::from(s.flex.len))
        .filter_map(|(&t, (&slot, abil))| Some((slot, *abil.get(usize::from(t))?)))
        .min_by_key(|&(slot, _)| slot);
    Ok((pick.map(|(s, i)| Auto::Activate(s, i)), flex))
}

/// The rule's step for `seat` paying `pips` (the module doc): pay, the
/// lowest-slot source of the plan, or ask.
pub fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &Pips,
) -> Auto {
    next_except(cx, seat, pips, Bar::NONE, 0)
}

/// [`next`] leaving out what `bar` bars: the reserved slot of an activation
/// whose cost has `{T}`, which never taps its own source for mana (CR 601.2h, 602.5a). The slot
/// starts in `taken` in the greedy step and is skipped in the flexible one.
pub fn next_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &impl PipCost,
    bar: Bar,
    admit: u128,
) -> Auto {
    try_next_except(cx, seat, pips, bar, admit, None).unwrap_or(Auto::Ask)
}

/// Fallible [`next_except`]: propagates view-pool capacity stalls (D5). `taps`
/// is the tap leg the activation has yet to pay (CR 601.2h).
pub(crate) fn try_next_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &impl PipCost,
    bar: Bar,
    admit: u128,
    taps: Option<&act_::TapCost>,
) -> Result<Auto, StepError> {
    let pips = pips.wide();
    if let Some(t) = taps {
        return tap_cost::step(cx, seat, &pips, (bar, admit), t);
    }
    let first = mechanical_step(cx, seat, &pips, bar.reserved(), admit)?;
    costly_step(cx, seat, &pips, (bar, admit), first)
}

/// Rules 3 to 5 of the module doc, when the mechanical step `first` asks.
fn costly_step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    (bar, admit): (Bar, u128),
    first: Auto,
) -> Result<Auto, StepError> {
    match first {
        // Free sources cannot pay alone: life (CR 118.3, 119.4) before a sacrifice.
        Auto::Ask => {
            let rule = costly_rule(cx, seat, pips, (bar, admit))?;
            let own = match rule {
                Auto::Activate(s, i) => Some((s, i)),
                _ => None,
            };
            let next = act_::given_step(cx, &bar, own);
            let next = match next.filter(|_| next == own) {
                Some(pick) => act_::judged_instead(cx, (seat, pips, admit), pick)?,
                None => next,
            };
            Ok(next.map_or(Auto::Ask, |(s, i)| Auto::Activate(s, i)))
        }
        a => Ok(a),
    }
}

/// Rules 3 to 5 themselves.
fn costly_rule<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    (bar, admit): (Bar, u128),
) -> Result<Auto, StepError> {
    if let Some((s, i)) = act_::try_first_life(cx, seat, bar, pips, admit)? {
        return Ok(Auto::Activate(s, i));
    }
    if let Some((s, i)) = act_::try_first_sacrificing(cx, seat, bar, pips, admit)? {
        return Ok(Auto::Activate(s, i));
    }
    // Then a source that costs mana (filter) or gives up a chosen object,
    // sharing one full potential walk.
    if let Some((s, i)) = act_::try_first_filter_or_chosen(cx, seat, bar, pips, admit)? {
        return Ok(Auto::Activate(s, i));
    }
    tap_last::step(cx, seat, pips, bar, admit)
}

/// Canonical subset payment step (rule 2 of the module doc; D-XPAR1):
/// collects ready mechanical sources (excluding `reserved`), runs
/// [`plan::best_admit`], and returns [`Auto::Activate`] for the lowest-slot
/// chosen source. Returns `Ok(None)` when the candidate cap or node budget is
/// exceeded, a non-uniform multi-ability source is present, or no subset
/// pays, so [`mechanical_step`] falls back to its flexible step and greedy
/// loop.
fn canonical_step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &Pips,
    cells: &[u32; unit::CELLS],
    reserved: Option<u16>,
    admit: u128,
) -> Result<Option<Auto>, StepError> {
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let asked = kept::Asked {
        seat,
        pips: *pips,
        reserved,
        admit,
    };
    if let Some(a) = kept::next(cx, asked, cells) {
        return Ok(Some(a));
    }
    let mut cands = [plan::Cand::EMPTY; plan::MAX_CANDS];
    let Some((n, steady)) = plan::collect_steady(cx, seat, reserved, admit, &mut cands) else {
        return Ok(None);
    };
    let Some(slice) = cands.get(..n) else {
        return Ok(None);
    };
    let mut chosen = [false; plan::MAX_CANDS];
    let Some(out) = chosen.get_mut(..n) else {
        return Ok(None);
    };
    if plan::best_admit(cells, pips, slice, admit, out).is_none() {
        return Ok(None);
    }
    let Some((idx, ty, step)) = first_of(cells, pips, (slice, out), admit) else {
        return Ok(None);
    };
    if steady {
        kept::keep(cx, asked, cells, (slice, out), (idx, ty));
    }
    Ok(Some(step))
}

/// The step that taps the lowest-slot source of the chosen set `out` of `slice`,
/// with its index and the type a flexible one is assigned.
fn first_of(
    cells: &[u32; unit::CELLS],
    pips: &Pips,
    (slice, out): (&[plan::Cand], &[bool]),
    admit: u128,
) -> Option<(usize, u8, Auto)> {
    let (idx, cand) = slice
        .iter()
        .enumerate()
        .filter(|&(i, _)| out.get(i).copied().unwrap_or(false))
        .min_by_key(|&(_, c)| c.key)?;
    let (ty, abil) = match cand.yield_ {
        plan::Yield::Fixed { abil, .. } => (unit::NO_TYPE, abil),
        plan::Yield::Flex { .. } => {
            let mut assigned = [unit::NO_TYPE; plan::MAX_CANDS];
            let types = assigned.get_mut(..slice.len())?;
            if !plan::assign_admit(cells, pips, slice, out, admit, types) {
                return None;
            }
            let ty = types.get(idx).copied()?;
            (ty, cand.ability_for(ty)?)
        }
    };
    Some((idx, ty, Auto::Activate(cand.key as u16, abil)))
}

/// The mechanical part of [`try_next_except`] (rules 1 to 3 of the module doc).
fn mechanical_step<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    reserved: Option<u16>,
    admit: u128,
) -> Result<Auto, StepError> {
    let cells = mana::pool(cx.g, seat);
    if mana::plan(&cells, pips, admit).is_some() {
        return Ok(Auto::Pay);
    }
    // The canonical plan first (D-XPAR1); the flexible step and the greedy loop are its fallback.
    if let Some(p) = pips.as_pips()
        && let Some(a) = canonical_step(cx, seat, &p, &cells, reserved, admit)?
    {
        return Ok(a);
    }
    bounded::step(cx, seat, pips, cells, (reserved, None), admit)
}
