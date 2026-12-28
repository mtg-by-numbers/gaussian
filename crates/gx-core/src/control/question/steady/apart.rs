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

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::spec::facet;
use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::subtype_kinds::ty;
use gx_prog::touch::Touch;
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone;
use gx_view::ce;
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::super::super::activate::question::{counts, leaving};
use super::super::super::activate::{self, SLOT_WORDS, ability_of, mana_mask};
use super::super::super::{Ctx, GameStore, StepError};
use super::super::Asked;
use super::super::hand::{has, mark};
use super::{idle, leaves};

/// What decides about the effect of entry `e` where it is worked out anew for the condition of its static
/// ability alone (CR 611.3a): what that condition looks at, nothing where that is its source and no other
/// object, or where no cost reads what the static says ([`idle`]). `None` where the effect is worked out from more than that.
pub(in crate::control) fn anew<G: EmitStore, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    e: &CeEntry,
) -> Option<Touch> {
    let v = d.view();
    let row = e.flags & ce::flag::GRANTED == 0 && e.record == ce::NO_RECORD;
    // The entry has the condition, and the number of the ability on the face.
    if !row || e.reserve == 0 || prog.part(e.routine, e.part)?.op.is_anew() {
        return None;
    }
    let slot = e.src as u16;
    let s = g.regions().slots.get(usize::from(slot))?;
    let id = chars::ability_face(prog, chars::copies(v.ce_orders), s, v.chars, slot.into())?;
    let at = (id.0, id.1, (e.reserve >> 8) as u8);
    let own = prog.static_cond(at.0, at.1, at.2) == e.reserve as u8;
    let of = prog.statics(at.0, at.1).get(usize::from(at.2));
    own.then(|| {
        if ce::cond_of_itself(prog, at) || of.is_some_and(|s| idle(prog, s)) {
            Touch::NONE
        } else {
            ce::cond_touch(prog, at, false)
        }
    })
}

/// Marks in `set` the objects that change what `t` looks at when they leave the zone they are in.
pub(in crate::control) fn holders<G: GameStore>(g: &mut G, t: Touch, set: &mut [u32; SLOT_WORDS]) {
    let r = g.regions();
    for (i, s) in (0..).zip(r.slots) {
        let from = ce::zone_bit_of(s.zone, r.n);
        if from != 0 && Touch::leaves(from).meets(t) {
            mark(set, i);
        }
    }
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
/// ([`Leg::touch`]). One that looks at that object alone cannot start once it is gone, and starts with a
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
) -> Result<Touch, StepError> {
    if !l.of_source() {
        return Ok(l.touch());
    }
    let of = l.touch().but(facet::ZONE);
    let mut me = [0; SLOT_WORDS];
    mark(&mut me, slot);
    if of.facets & facet::COUNTERS != 0 && !marks(cx, seat, &me, true)? {
        return Ok(of.but(facet::COUNTERS));
    }
    Ok(of)
}

/// Whether paying `a` could change one of `there`, whose own condition reads that they are there,
/// or `marked`, whose own condition reads their counters.
pub(super) fn feels<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, does): (u8, Touch),
    (there, marked): (&[u32; SLOT_WORDS], &[u32; SLOT_WORDS]),
    a: &Asked,
) -> bool {
    let some = |s: &[u32; SLOT_WORDS]| s.iter().any(|&w| w != 0);
    let goes = does.facets & facet::ZONE != 0 && some(there) && {
        // Engine point (CR 611.3a, wrong): what leaves could end the condition of any object.
        let all = gx_state::mutant::on("judge-what-leaves-felt-elsewhere");
        all || leaving(a).iter().zip(there).any(|(g, t)| g & t != 0)
    };
    let counts = does.facets & facet::COUNTERS != 0 && some(marked);
    goes || counts && marks(cx, seat, marked, true).unwrap_or(true)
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
