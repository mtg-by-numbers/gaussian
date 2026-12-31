//! `gx-core::control::activate::costs::grant`: the use-limit mark of an
//! activated ability an effect granted ("activate only once", "activate only
//! once each turn", or "activate no more than N times each turn") belongs to
//! the grant, not to the routine (CR 602.5c, 113.2c).
//!
//! The grant is found as the layer-6 walk applies it ([`gx_view::chars::layer6_trace`]
//! reports each entry with its timestamp, CR 613.7), the ability's place among the
//! granted ones naming the entry. The mark value is 13 timestamp bits, and above
//! them the ability's place among the grants of that timestamp that are told apart (1 to 7; more fall
//! back to the routine's mark), stored in `ACT_ONCE_GRANT` (object-lifetime),
//! `ACT_ONCE_TURN_GRANT` (per-turn), `ACT_COUNT_GRANT` (per-turn fixed count), or
//! `ACT_TALLY_GRANT` (per-turn dynamic count). `gx-blob::canon` rewrites the
//! timestamp bits to the entry's rank, so the mark survives an export and import;
//! only a wrap (two live grants on one permanent 8192 timestamps apart) joins two
//! grants, and a rank is below 8192. The `Activate` frame keeps the key in its
//! `from` and `face` bytes (a spell's alone), made when the ability is offered and
//! when it begins.
//!
//! A mana ability has the key too: every reader has the ability from the board with its place
//! ([`Ability::place`]), so the listing, the mana potential and the payment search ask one mark. The colours of one
//! printed mana ability are abilities of their own with one limit, and have one key ([`shared`]). A static's grant carries its source's
//! timestamp, which changes only on entering, attaching to another host (to the same one
//! does nothing, CR 701.3c), turning face up or down, or transforming (CR 613.7a, 613.7e):
//! each ends the grant, moves it to another permanent or changes the face's abilities.
//!
//! An ability whose text names the object that gave it (CR 113.10, 201.5a, 400.7) has the key
//! too: as it goes on the stack [`by_key`] finds the grant again by it, before a cost can
//! move the giver, and [`keep_giver`] keeps the giver as the ability's named object (choice word 0, as an object
//! its cost named: last known once it leaves, CR 608.2h, and a copy takes it over, CR 707.10).
//!
//! An ability linked to another one of its card (CR 607.5) has the key for the same reason: the card it is of
//! is kept beside it, and beside each card it exiles ([`keep_origin`]).
//!
//! Cost: a granted "only once" ability pays one layer-6 walk per readiness test. Design:
//! [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use core::mem::offset_of;

use crate::marks::link::{LINK_ORIGIN, tag};
use gx_prog::spell::{Ability, leg};
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::act_sets;
use gx_view::ce::part::Op;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::{Ctx, FrameKind, GameStore, StepError};
use super::super::plain;

/// Where the frame keeps the key (two bytes: `from` and `face`, a spell's alone).
pub(in crate::control::activate) const KEY: usize = offset_of!(CastFrame, from);

/// The most granted abilities one walk of a permanent lists: only those asked for ([`given`]), so
/// that the others a permanent has take no place.
const LISTED: usize = 16;

/// One granted ability as the layer-6 walk gives it: its routine, the timestamp of the grant,
/// the object that made it, its place among all the abilities given and, for one of "all activated
/// abilities of" a set, the card it is of (0 for any other), and the name its limit shares with the other colours of one
/// printed mana ability (0 for none).
type Given = (u16, u32, u32, usize, u32, u16);

/// The abilities that `wanted` picks among those that effects gave the permanent in `slot`, in the walk's
/// order, and how many; `component`: among those of its lower components instead (CR 702.140e). `None` when the walk failed or there are more than [`LISTED`] of them. One
/// that is not told apart ([`super::keyed`]) takes no place in the list; it is counted in the place of the others.
fn given<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, component): (u16, bool),
    wanted: impl Fn(&Given) -> bool,
) -> Option<([Given; LISTED], usize)> {
    let prog = cx.env.derive.prog;
    // Engine point (CR 602.5c, 113.2c): wrong, an ability is not found among more than sixteen given ones.
    let every = gx_state::mutant::on("given-ability-lost-among-many");
    let mut others = 0usize;
    let mut list = [(0u16, 0u32, 0u32, 0usize, 0u32, 0u16); LISTED];
    let (mut n, mut all, mut over) = (0usize, 0usize, false);
    let env = &mut *cx.env;
    let walked = chars::layer6_trace(
        &*cx.g,
        &mut *cx.d,
        &env.derive.prog,
        &mut env.derive.work,
        usize::from(slot),
        &mut |s| {
            if !s.reaches {
                return;
            }
            match s.op {
                // CR 113.10b: a removal drops every grant before it.
                Op::RemoveAll => (n, all, over, others) = (0, 0, false, 0),
                Op::GrantActivated | Op::GrantTrigger => {
                    let r = s.arg as u16;
                    let Some(ab) = prog.ability_by_routine(r) else {
                        return;
                    };
                    all += 1;
                    let one = (r, s.ts, s.src, all - 1, s.of, shared(&ab));
                    // CR 702.140e, 731.2c: a merged permanent's own ability is counted by its routine,
                    // so one used before the merge stays used.
                    if s.own != component {
                        return;
                    }
                    others += 1;
                    over |= every && others > LISTED;
                    if !super::keyed(&ab) || !wanted(&one) {
                        return;
                    }
                    match list.get_mut(n) {
                        Some(d) => {
                            *d = one;
                            n += 1;
                        }
                        None => over = true,
                    }
                }
                _ => {}
            }
        },
    );
    (walked.is_ok() && !over).then_some((list, n))
}

/// What the limit of `ab` is named by where a printed mana ability is one ability for each colour: any of them uses it up
/// (CR 602.5b, 605.1a; [`super::once_per_turn_key`]). 0 for any other ability.
fn shared(ab: &Ability<'_>) -> u16 {
    let once = |l: &&gx_prog::spell::Leg| {
        matches!(l.kind, leg::ONCE_PER_TURN | gx_prog::spell_legs::ONCE_EVER)
    };
    let limit = ab.costs.iter().find(once);
    limit.map_or(0, |l| super::once_per_turn_key(l.n, 0))
}

/// The mark value of grant `j` of `list`, which has every grant of its timestamp: the colours of one mana ability
/// ([`shared`]) have one; 0 past the seventh of one
/// timestamp.
///
/// Known limit: a card in the sets of two statics of one permanent gives each ability twice with one
/// timestamp, and when the first static goes the second one's takes its mark. No two cards with a limit or
/// a count reach that today.
fn mark(list: &[Given], j: usize) -> u16 {
    let Some(&one) = list.get(j) else {
        return 0;
    };
    let ts = one.1;
    let same = |a: &Given, b: &Given| b.5 != 0 && (a.1, a.2, a.4, a.5) == (b.1, b.2, b.4, b.5);
    let first = list.iter().position(|e| same(e, &one)).unwrap_or(j);
    let before = list.iter().take(first).enumerate();
    let place = before
        .filter(|(i, e)| e.1 == ts && !list.iter().take(*i).any(|d| same(d, e)))
        .count()
        + 1;
    match u16::try_from(place) {
        Ok(p) if p < 8 => p << 13 | (ts & 0x1FFF) as u16,
        _ => 0,
    }
}

/// The mark value of the ability `ab` of the permanent in `slot`: 0 when it is a printed
/// ability or the grant cannot be found, and the mark is then the routine's.
pub(super) fn key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> u16 {
    // Engine point `once-ever-grant-key-ignored` (CR 602.5c): wrong, a granted
    // ability is marked by its routine, as a printed one is.
    if gx_state::mutant::on("once-ever-grant-key-ignored") {
        return 0;
    }
    find(cx, slot, ab).map_or(0, |(list, j)| mark(&list, j))
}

/// The abilities [`given`] to the permanent in `slot` with the timestamp of `ab`, and which of them is that one; `None` for a printed one. Two walks: the first finds
/// the ability, the second those that share its timestamp.
fn find<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> Option<([Given; LISTED], usize)> {
    let (i, routine) = (ab.place().checked_sub(1)?, ab.effect.routine);
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars).ok()?;
    let face = plain::face_of(cx.g, &*cx.d, prog, slot);
    let own = face.map_or(0, |(card, f)| act_sets::own_count(prog, card, f));
    let j = usize::from(i.checked_sub(own)?);
    let (one, 1) = given(cx, (slot, false), |g| (g.0, g.3) == (routine, j))? else {
        return None;
    };
    let ts = one.first()?.1;
    let (list, n) = given(cx, (slot, false), |g| g.1 == ts)?;
    (list.iter().take(n))
        .position(|g| g.3 == j)
        .map(|k| (list, k))
}

/// Whether the ability at place `at` of the merged permanent in `slot`, whose routine is `routine`, is one
/// of a component under its top: the permanent's own, as a printed one is (CR 702.140e).
#[cold]
#[inline(never)]
pub(super) fn component<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    routine: u16,
    at: usize,
) -> bool {
    cx.pull(ViewId::Chars).is_ok()
        && given(cx, (slot, true), |g| (g.0, g.3) == (routine, at)).is_some_and(|(_, n)| n == 1)
}

/// The card that the ability `ab` of the permanent in `slot` is of, as
/// `gx_prog::filter::FilterCx::origin` has it: for its targets before it is on the stack.
#[cold]
#[inline(never)]
pub(super) fn asker<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
) -> u32 {
    let of = find(cx, slot, ab).and_then(|(list, j)| list.get(j).map(|g| g.4));
    of.filter(|&o| o != 0)
        .map_or(0, |o| 1 << 16 | u32::from(tag(o)))
}

/// Whether the text or the cost of `ab` names the object that gave it (CR 113.10, 201.5a).
fn names(ab: &Ability<'_>) -> bool {
    gx_prog::spell::names_giver(ab.effect.ops) || gx_prog::spell::takes_giver(ab.costs)
}

/// `body`, which asks whether the cost of the ability `ab` of the permanent in `slot` can be
/// paid, with the object that gave the ability known to a part that takes it ([`taken`]).
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn with_giver<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    R,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    body: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> R,
) -> R {
    let found = find(cx, slot, ab);
    let giver = found.and_then(|(list, j)| list.get(j).map(|g| g.2));
    let was = core::mem::replace(&mut cx.cost_giver, giver.unwrap_or(0));
    let out = body(cx);
    cx.cost_giver = was;
    out
}

/// The first object attached to the permanent in `me`, for a wrong engine alone.
#[cold]
fn first_attached<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
) -> u32 {
    let host = super::event::object(cx.g, usize::from(me)).to_u32();
    let on = (cx.g.regions().slots.iter()).position(|s| s.attached == host);
    on.map_or(0, |si| super::event::object(cx.g, si).to_u32())
}

/// The object that gave the ability of the `Activate` frame `f`, where its cost takes it ([`keep_giver`]).
pub(super) fn of_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: crate::control::FrameRef,
) -> u32 {
    let on = cx.read(usize::from(f.at) + super::super::targets::STACK_OBJ, 4) as u32;
    crate::trigger::beside(cx.g, on, gx_prog::filter::prop::GIVEN_BY).unwrap_or(0)
}

/// The object that a cost part of an ability of the permanent in `me` takes because it gave the ability (CR
/// 113.10, 201.5a, 602.2b): what the ability on the stack keeps ([`keep_giver`]) while its cost is paid, and
/// before that what [`with_giver`] found. 0, which nothing is, where neither is known.
pub(super) fn taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    me: u16,
) -> u32 {
    // Engine point (CR 201.5a, 400.7): wrong, the first object attached to the one with the ability is taken.
    if gx_state::mutant::on("giver-cost-takes-the-first-attached") {
        return first_attached(cx, me);
    }
    let prog = cx.env.derive.prog;
    let mut next = cx.top();
    while let Some(f) = next {
        let at = usize::from(f.at);
        let own = f.kind == FrameKind::Activate
            && ObjRef::from_u32(cx.read(at + super::OBJ, 4) as u32).slot == me
            && cx.read(at + super::super::FLAGS, 1) as u8 & super::super::flag::COST_ONLY == 0;
        let routine = cx.read(at + super::super::ABILITY, 2) as u16;
        if own
            && (prog.ability_by_routine(routine))
                .is_some_and(|ab| gx_prog::spell::takes_giver(ab.costs))
        {
            return of_frame(cx, f);
        }
        next = cx.frame(f.below);
    }
    cx.cost_giver
}

/// For the ability `ab`, just put on the stack as `o` by the frame at `at`, when an effect gave its
/// source `src` an ability: keeps the giver when the text of `ab` names it ([`keep_giver`]), and the card
/// it is of when it is linked to another ability of that card ([`keep_origin`]).
#[inline]
pub(in crate::control::activate) fn named_giver<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (src, o): (ObjRef, ObjRef),
    at: usize,
    ab: &Ability<'_>,
) -> Result<(), StepError> {
    if chars::grants_at(cx.d.view().chars, usize::from(src.slot)).1 == 0 {
        return Ok(());
    }
    let (named, linked) = (names(ab), ab.is_linked());
    if !named && !linked {
        return Ok(());
    }
    let key = cx.read(at + KEY, 2) as u16;
    // A printed ability has no key; one that names its giver is never printed.
    if key == 0 && !named {
        return Ok(());
    }
    let giver = by_key(cx, src, (ab.effect.routine, key))?;
    if named {
        keep_giver(cx, (src, o), giver.2)?;
    }
    if linked && giver.4 != 0 {
        keep_origin(cx, (src, o), giver.4)?;
    }
    Ok(())
}

/// The ability of `src` with this routine and mark value. One that cannot be told is the counted
/// stall: the ability never resolves without what it was given with, or with another.
#[cold]
#[inline(never)]
fn by_key<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: ObjRef,
    (routine, key): (u16, u16),
) -> Result<Given, StepError> {
    let near = |g: &Given| (g.1 ^ u32::from(key)) & 0x1FFF == 0;
    let found = given(cx, (src.slot, false), near).and_then(|(list, n)| {
        let of = |j: &usize| list.get(*j).is_some_and(|g| g.0 == routine) && mark(&list, *j) == key;
        let mut all = (0..n).filter(of);
        let j = all.next().filter(|_| key != 0 && all.next().is_none())?;
        list.get(j).copied()
    });
    found.ok_or(untold())
}

/// The counted stall of an ability whose giver cannot be told.
pub(super) const fn untold() -> StepError {
    StepError::Stall(CapacityExceeded {
        what: Capacity::Listing,
        need: 1,
        free: 0,
    })
}

/// Keeps `giver`, the object that gave the ability `o`, just put on the stack from `src`, as the
/// ability's named object (CR 113.10, 201.5a, 400.7).
fn keep_giver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (src, o): (ObjRef, ObjRef),
    giver: u32,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(crate::trigger::named_giver(giver, src.to_u32()))
        .with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Keeps the card `of` that the ability `o` of `src` is of ([`LINK_ORIGIN`]; CR 607.5). What `src` chose
/// for an ability of its own is no choice for this one (CR 607.5a).
fn keep_origin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (src, o): (ObjRef, ObjRef),
    of: u32,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(o.to_u32())
        .with_b(u32::from(LINK_ORIGIN) | u32::from(tag(of)) << 16);
    cx.emit_with(&ev, &[])?;
    if crate::chosen::has_choice(cx.g, src.to_u32()) {
        let b = cx.batch()?;
        cx.emit_with(&crate::chosen::unlinked_row(o.to_u32(), 0, b), &[])?;
    }
    Ok(())
}
