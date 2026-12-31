//! `gx-core::act::left_types`: the creature types a target last had, for a word whose two targets must
//! share one (CR 205.3m, 608.2b, 608.2h).
//!
//! Such a spell looks at its targets again as it resolves. One may have left by then, and the other
//! stays legal only if it shares a creature type with that one as it last existed: its types may have
//! changed since they were chosen. So [`note`] writes them with the batch that takes a target
//! away, one link row for each (`marks::link::LEFT_TYPES`), and [`of`] is their one reader.
//!
//! The rows are on the object that left, not on the spell: what it last was is the same for every spell
//! and ability that targets it. So a copy of the spell reads them too, whenever it was made (CR 707.10,
//! 707.10c: it has the same targets unless new ones are chosen). A card that comes back is another object
//! and has none (CR 400.7). The turn sweep frees them; the stack is empty by then.
//!
//! An object with no creature type has one row that says so. No row at all is an object nobody asked
//! about, or a save from before the rows: the two shared a type as they were chosen, and still do.
//!
//! Only a program with such a word has rows (`gx_prog::rare::LEFT_TYPES`): any other pays one test of
//! that bit, beside those of the same word.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::{OBJECT_SUBTYPE_CELLS, ObjectSubtypes};
use gx_state::event::emit::LINK_BY_VALUE;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::{ActError, lki};
use crate::marks::link::{LEFT_CONTROLLER, LEFT_TYPES};
use crate::marks::used_rows;
use crate::replace::ReplError;

/// Whether `ev` takes the object it names out of its zone: a move, or a cast from there (CR 601.2a).
fn leaves(ev: &Event) -> bool {
    lki::is_object_move(ev) || ev.event_kind() == Some(K::PushSpell)
}

/// Keeps, before `rows` are written, the creature types of each object they take away that is a
/// target of such a word on the stack.
#[cold]
#[inline(never)]
pub(crate) fn note<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    for ev in rows.iter().filter(|ev| leaves(ev)) {
        let want_types =
            !gx_state::mutant::on("left-target-types-not-kept") && asked(g, pcx.prog, ev.a);
        let want_ctl = !gx_state::mutant::on("left-target-controller-not-kept")
            && asked_controller(g, pcx.prog, ev.a);
        if !want_types && !want_ctl {
            continue;
        }
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        if want_types {
            for value in types(g, d, pcx.prog, ev.a).into_iter().flatten() {
                let row = Event::new(K::LinkSet, batch)
                    .with_a(ev.a)
                    .with_b(u32::from(LEFT_TYPES) | u32::from(value) << 16)
                    .with_cause(LINK_BY_VALUE);
                emit::<J, L, G>(g, d, log, &row, &[])
                    .map_err(|err| ActError::Emit { row: 0, err })?;
            }
        }
        if want_ctl && let Some(ctl) = current_controller(g, d, ev.a) {
            let row = Event::new(K::LinkSet, batch)
                .with_a(ev.a)
                .with_b(u32::from(LEFT_CONTROLLER) | u32::from(ctl) << 16)
                .with_cause(LINK_BY_VALUE);
            emit::<J, L, G>(g, d, log, &row, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
    }
    Ok(())
}

/// The controller of live object `o` before the batch moves it.
fn current_controller<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    o: u32,
) -> Option<u8> {
    let si = resolve(g.regions().slots, ObjRef::from_u32(o))?;
    match chars::get(&d.view(), usize::from(si)) {
        Some(e) => Some(e.controller()),
        None => g
            .regions()
            .slots
            .get(usize::from(si))
            .map(|s| s.controller()),
    }
}

/// Whether a spell or ability on the stack has object `o` as a target referenced by a target
/// filter's `reads_target_controller()` (`ControllerOf(Target(i))`, CR 608.2b, 608.2h).
fn asked_controller<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, o: u32) -> bool {
    let r = g.regions();
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let mut on = stack.iter().filter_map(|&i| r.slots.get(usize::from(i)));
    on.any(|s| {
        let Some((first, n)) = gx_state::event::emit::stack_word::run(s.targets_at) else {
            return false;
        };
        let chosen = r.targets.get(first..first + n).unwrap_or(&[]);
        if !chosen.iter().any(|t| t.to_u32() == o) {
            return false;
        }
        crate::control::resolve::effect_of(prog, s).is_some_and(|e| {
            (e.targets.iter().enumerate()).any(|(k, t)| {
                let is = |k: usize| chosen.get(k).is_some_and(|t| t.to_u32() == o);
                t.filter.reads_target_controller()
                    && (is(k)
                        || t.pair_rule()
                            .is_some_and(|a| is(usize::from(a.value as u8))))
            })
        })
    })
}

/// The controller object `o` last had when it left, if recorded under [`LEFT_CONTROLLER`].
pub(crate) fn controller_of<G: EmitStore + ?Sized>(g: &mut G, o: u32) -> Option<u8> {
    let r = g.regions();
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .find(|l| l.link == LEFT_CONTROLLER && l.owner == o)
        .and_then(|l| u8::try_from(l.value).ok())
}

/// The value of each row of object `o`, which is still there: its creature types, or one 0 for none.
fn types<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    o: u32,
) -> [Option<u16>; OBJECT_SUBTYPE_CELLS] {
    let e = resolve(g.regions().slots, ObjRef::from_u32(o))
        .and_then(|si| chars::get(&d.view(), usize::from(si)));
    let Some(e) = e else {
        return [None; OBJECT_SUBTYPE_CELLS];
    };
    let all = e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0;
    values(chars::creature_types_of(
        prog,
        chars::subtypes(prog, &e),
        all,
    ))
}

/// The value of each row for the creature types `ids` (0 is none): one 0 when there are none.
fn values(ids: ObjectSubtypes) -> [Option<u16>; OBJECT_SUBTYPE_CELLS] {
    let mut out = ids.map(|id| (id != 0).then_some(id));
    // Engine point (CR 608.2h): wrong, an object with no type leaves no row.
    if !gx_state::mutant::on("typeless-target-forgotten")
        && out.iter().all(Option::is_none)
        && let Some(first) = out.first_mut()
    {
        *first = Some(0);
    }
    out
}

/// Whether a spell or ability on the stack has object `o` as one of two targets that must share a
/// creature type.
fn asked<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, o: u32) -> bool {
    let r = g.regions();
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
    let mut on = stack.iter().filter_map(|&i| r.slots.get(usize::from(i)));
    on.any(|s| {
        let Some((first, n)) = gx_state::event::emit::stack_word::run(s.targets_at) else {
            return false;
        };
        let chosen = r.targets.get(first..first + n).unwrap_or(&[]);
        if !chosen.iter().any(|t| t.to_u32() == o) {
            return false;
        }
        crate::control::resolve::effect_of(prog, s).is_some_and(|e| {
            (e.targets.iter().enumerate()).any(|(k, t)| {
                let is = |k: usize| chosen.get(k).is_some_and(|t| t.to_u32() == o);
                t.filter.shares_creature_type()
                    && (is(k)
                        || t.filter
                            .alike()
                            .is_some_and(|a| is(usize::from(a.value as u8))))
            })
        })
    })
}

/// The creature types object `o` last had, if they were kept as it left.
pub(crate) fn of<G: EmitStore + ?Sized>(g: &mut G, o: u32) -> Option<ObjectSubtypes> {
    let r = g.regions();
    let mut out = [0; OBJECT_SUBTYPE_CELLS];
    let mut n = 0;
    // Engine point (CR 400.7): wrong, every object the card was counts.
    let card = gx_state::mutant::on("left-types-of-the-card");
    let same = |a: u32| a == o || card && ObjRef::from_u32(a).slot == ObjRef::from_u32(o).slot;
    let kept = used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|l| l.link == LEFT_TYPES && same(l.owner));
    for (to, l) in out.iter_mut().zip(kept) {
        *to = l.value;
        n += 1;
    }
    // Engine point (CR 608.2h): wrong, what left has no type.
    if n > 0 && gx_state::mutant::on("left-target-shares-none") {
        return Some([0; OBJECT_SUBTYPE_CELLS]);
    }
    (n > 0).then_some(out)
}
