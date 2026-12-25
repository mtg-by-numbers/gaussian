//! `gx-core::control::question::steady::apart`: which objects a payment changes, where a condition
//! looks at some objects only (CR 122.1, 601.2g, 602.5b, 611.3a).
//!
//! A mana ability that puts a counter on its own source, or removes one there, changes that object
//! alone, and what a cost gives up is known by name. So a condition on the counters of its own source
//! stays what it is while neither happens to that source, and what the lands could produce (CR 106.7)
//! stays while no land leaves or gets a counter and none of them counts something.
//!
//! Cost: read only where such a condition meets such a payment.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::filter::{Filter, atom};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::spec::facet;
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::subtype_kinds::ty;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::ce::part::{Op as Layer, Part, static_cond as cond};
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::super::super::activate::question::{counts, leaving};
use super::super::super::activate::{self, SLOT_WORDS, ability_of, mana_mask};
use super::super::super::{Ctx, GameStore, StepError};
use super::super::Asked;
use super::super::hand::{has, mark};
use super::{by, leaves, of_leg};

/// Whether `f`, the condition of a static ability on its own source, looks at that object alone.
pub(super) fn itself(f: &Filter) -> bool {
    let own = [
        atom::SOURCE,
        atom::SUBTYPE,
        atom::SUBTYPE_IN,
        atom::TYPE_ANY,
        atom::COUNTERS,
    ];
    let mut atoms = f.atoms.iter().take(usize::from(f.atoms_n));
    (f.self_reads | f.ctx_reads) & facet::ATTACH == 0 && atoms.all(|a| own.contains(&a.kind))
}

/// Whether part `part` of `routine`, the effect of a static ability of the object in `slot`, is worked
/// out anew for the condition of that ability alone, which looks at no other object (CR 611.3a).
/// `reserve` is that of its entry: the condition, and the number of the ability on the face.
pub(in crate::control) fn alone<G: EmitStore, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    slot: u16,
    reserve: u16,
    (routine, part): (u16, u8),
) -> bool {
    let v = d.view();
    let counts = |p: Part| p.op.is_pt_count() || p.op == Layer::GrantStatic;
    if reserve as u8 != cond::SOURCE_MATCHES || prog.part(routine, part).is_none_or(counts) {
        return false;
    }
    let s = g.regions().slots.get(usize::from(slot));
    let copies = chars::copies(v.ce_orders);
    let id = s.and_then(|s| chars::ability_face(prog, copies, s, v.chars, slot.into()));
    let of = id.and_then(|id| prog.static_cond_filter(id.0, id.1, (reserve >> 8) as u8));
    of.is_some_and(itself)
}

/// Whether `ab` puts counters on something, or with `off` removes some; then whether on another object
/// than its source.
fn moves(ab: &Ability<'_>, off: bool) -> (bool, bool) {
    let cost = |k| ab.costs.iter().any(|l| l.kind == k);
    let own = cost(leg::ADD_COUNTERS_SELF) || off && cost(leg::REMOVE_COUNTERS_SELF);
    let is = |o: &Op| o.is(Opcode::AddCounters) || off && o.is(Opcode::RemoveCounters);
    let here = |o: &Op| {
        Instr::decode(*o).is_ok_and(|i| matches!(i.args.first(), Some(Arg::Ctx(Slot::Source))))
    };
    let mut ops = ab.effect.ops.iter().filter(|o| is(o)).peekable();
    let any = ops.peek().is_some();
    (own || any, ops.any(|o| !here(o)))
}

/// Whether a mana ability of `seat` puts a counter on one of `objs`, or with `off` removes one there.
pub(in crate::control) fn marks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    objs: &[u32; SLOT_WORDS],
    off: bool,
) -> Result<bool, StepError> {
    // Engine point (CR 122.1, wrong): a counter on one object could change another.
    let all = gx_state::mutant::on("judge-counter-felt-elsewhere");
    activate::any_mana_ability(cx, seat, |slot, ab| {
        let (any, far) = moves(ab, off);
        any && (far || all || has(objs, slot))
    })
}

/// What could change condition `l` of a mana ability of the object in `slot`, which is off
/// ([`of_leg`]). One that looks at that object alone cannot start once it is gone, and starts with a
/// counter only where one can be put or removed.
pub(in crate::control) fn of_own_leg<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    l: &Leg,
) -> Result<u8, StepError> {
    let mut of = of_leg(l);
    if l.kind != leg::REQUIRES_CONTROL || l.n != leg::SOURCE_MATCHES || !itself(&l.filter) {
        return Ok(of);
    }
    of &= !by::MOVE;
    let mut me = [0; SLOT_WORDS];
    mark(&mut me, slot);
    if of & by::COUNTER != 0 && !marks(cx, seat, &me, true)? {
        of &= !by::COUNTER;
    }
    Ok(of)
}

/// Whether paying `a` could change one of `there`, whose own condition reads that they are there,
/// or `marked`, whose own condition reads their counters.
pub(super) fn feels<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, does): (u8, u8),
    (there, marked): (&[u32; SLOT_WORDS], &[u32; SLOT_WORDS]),
    a: &Asked,
) -> bool {
    let some = |s: &[u32; SLOT_WORDS]| s.iter().any(|&w| w != 0);
    let goes = does & by::MOVE != 0 && some(there) && {
        // Engine point (CR 611.3a, wrong): what leaves could end the condition of any object.
        let all = gx_state::mutant::on("judge-what-leaves-felt-elsewhere");
        all || leaving(a).iter().zip(there).any(|(g, t)| g & t != 0)
    };
    goes || does & by::COUNTER != 0 && some(marked) && marks(cx, seat, marked, true).unwrap_or(true)
}

/// Whether paying `a` could change what a land could produce (CR 106.7): one leaves, or a counter is
/// put on one or removed; or one counts something, or adds by a condition.
pub(super) fn lands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> bool {
    let set = land_set(cx);
    let goes = leaves(a) && leaving(a).iter().zip(&set).any(|(g, s)| g & s != 0);
    goes || a.counters && marks(cx, seat, &set, true).unwrap_or(true) || counted(cx, &set)
}

/// The lands there are, whoever has them.
fn land_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> [u32; SLOT_WORDS] {
    let mut set = [0; SLOT_WORDS];
    let r = cx.g.regions();
    let v = cx.d.view();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    for &si in field {
        // Engine point (CR 106.7, wrong): what any permanent is could change what the lands produce.
        let any = gx_state::mutant::on("judge-lands-feel-everything");
        if any || chars::get(&v, si.into()).is_none_or(|e| chars::types(&e) & ty::LAND != 0) {
            mark(&mut set, si);
        }
    }
    set
}

/// Whether some land has a mana ability whose amount is counted or depends on a condition.
pub(in crate::control) fn lands_count<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let set = land_set(cx);
    counted(cx, &set)
}

/// Whether one of `lands` has a mana ability whose amount is counted or depends on a condition.
fn counted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    lands: &[u32; SLOT_WORDS],
) -> bool {
    (0..SLOT_WORDS as u16 * 32)
        .filter(|&s| has(lands, s))
        .any(|slot| {
            let Ok(mut want) = mana_mask(cx, slot) else {
                return true;
            };
            while want != 0 {
                let i = want.trailing_zeros() as u8;
                want &= want - 1;
                let ab = ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
                if ab.is_some_and(|ab| ab.mana && counts(&ab)) {
                    return true;
                }
            }
            false
        })
}
