//! `gx-core::control::choose::departed`: a source of damage that has ceased to
//! exist, chosen through its ability on the stack (CR 609.7a, 111.7, 113.7a).
//!
//! A token sacrificed for its own ability, or for the cost of a spell that reads it, is a
//! legal choice of a source of damage: an object on the stack refers to it. So is one that a
//! target, the event of a trigger, a shield or a delayed trigger names. It has no slot any
//! more, and a choice is a set of slots, so another slot stands for it ([`stand_ins`]): the
//! slot of its own ability, which is never a source of damage itself (CR 120.7), else that of
//! another ability on the stack, else a free slot that held something before; with none of these
//! left the token is no choice.
//!
//! Which slot stands for which token is worked out anew each time, and the shield made from the
//! pick reads the source back the same way ([`named`]). The two agree: the store does not change
//! between the pick and the shield, and what may be chosen is read again before each decision
//! (`mixed::again`), since a player may leave while the choice is open.
//!
//! What the filter of the choice asks (CR 608.2h) comes, for a token of its own ability, from the
//! last-known-information row that the ability holds; for any other, from two link rows of the
//! token ([`GONE_CARD`], [`GONE_LOOKS`]), which `act::gone_token` keeps while something names it.
//!
//! A source is offered once. A player is shown the source, not the slot ([`shown`]).
//!
//! Cost: when the choice is posed, one read per slot, last-known-information row and link row, and
//! one of all that waits to act per token that is remembered.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::subtype_kinds::ty;
use gx_state::event::emit::RegionsRef;
use gx_state::event::{EmitStore, Regions, push_ability};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{Lki, Slot};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::ce::part::copy_val;
use gx_view::chars;

use super::mixed::{self, used};
use crate::act::gone_token;
use crate::control::{Ctx, GameStore, StepError};
use crate::marks::link::{GONE_CARD, GONE_LOOKS};

/// Whether the object `raw` is in no zone any more: a token, a
/// copy or an ability that has ceased to exist, or an object that left the game. A card
/// that only changed zones keeps its slot and is offered as itself (`mixed::referred`).
fn gone(slots: &[Slot], raw: u32) -> bool {
    if raw < crate::exec::SEAT_LIMIT || raw == gx_state::event::emit::SOURCELESS {
        return false;
    }
    let o = ObjRef::from_u32(raw);
    slots.get(usize::from(o.slot)).is_some_and(|s| {
        let reused = s.incarnation != o.incarnation
            && (s.stack_source != 0 || s.status & (status::TOKEN | status::COPY) != 0);
        s.zone == zone::NONE || reused
    })
}

/// The last-known information of the source of the ability `a` on the stack, when that is gone.
fn own<'a>(r: &Read<'a>, a: &Slot) -> Option<Gone<'a>> {
    if a.zone != zone::stack(r.n) || !gone(r.slots, a.stack_source) {
        return None;
    }
    let row = usize::from((a.cast_flags & push_ability::LKI_MASK).checked_sub(1)?);
    let l = r.lki.get(row).filter(|_| used(r.lki_free, row))?;
    (l.old == a.stack_source).then_some(Gone::Row(l))
}

/// The object of last-known-information row `row`, its card and its [`looks`], when that object is gone,
/// something names it by its whole word and no link rows say this of it yet: an ability that triggered as
/// it left, say (CR 603.10a). One that no more than a tag fits was left out as it went.
pub(crate) fn unrecorded<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn gx_view::derive::Program,
    row: usize,
) -> Option<(u32, u16, u16)> {
    let l = r.lki.get(row).filter(|_| used(r.lki_free, row))?;
    let has = |id: u16| {
        let mut all = r.links.iter().enumerate();
        all.any(|(k, x)| x.link == id && x.owner == l.old && used(r.links_free, k))
    };
    if !gone(r.slots, l.old) || has(GONE_CARD) && has(GONE_LOOKS) {
        return None;
    }
    if !named_by_word(r, prog, l.old) {
        return None;
    }
    let e = chars::from_bytes(&l.chars_copy);
    Some((l.old, card(&e), looks(&e, l.owner(), chars::was_spell(&e))))
}

/// What is known of an object that is gone.
#[derive(Clone, Copy)]
enum Gone<'a> {
    /// Its last-known-information row.
    Row(&'a Lki),
    /// The values of its two link rows: the object, its card and its [`looks`].
    Links(u32, u16, u16),
}

/// The value of a token's [`GONE_LOOKS`] row: its colours in bits 0 to 4, whether it was an
/// artifact and whether it was a land in bits 5 and 6, its controller in bits 7 to 9, its owner in
/// bits 10 to 12, its face in bits 13 and 14, and in bit 15 whether it was a copy of a spell. All
/// that the filter of a source choice asks (`gx-compile`'s `source_props`) and that a player is shown.
pub(crate) fn looks(e: &ChEntry, owner: u8, spell: bool) -> u16 {
    let types = chars::types(e);
    let is = |bit: u16| u16::from(types & bit != 0);
    u16::from(chars::colours(e) & 0x1F)
        | is(ty::ARTIFACT) << 5
        | is(ty::LAND) << 6
        | u16::from(e.controller() & 7) << 7
        | u16::from(owner & 7) << 10
        | u16::from(copy_val::face(e.copy) & 3) << 13
        | u16::from(spell) << 15
}

/// The card a token was, 0 for one that was face down.
pub(crate) fn card(e: &ChEntry) -> u16 {
    if copy_val::face(e.copy) & copy_val::PROFILE == 0 {
        copy_val::card(e.copy)
    } else {
        0
    }
}

impl Gone<'_> {
    /// The object it was.
    fn obj(self) -> u32 {
        match self {
            Gone::Row(l) => l.old,
            Gone::Links(o, ..) => o,
        }
    }

    /// Its characteristics, as far as the filter of a source choice asks.
    fn chars(self) -> ChEntry {
        match self {
            Gone::Row(l) => chars::from_bytes(&l.chars_copy),
            Gone::Links(_, card, looks) => {
                let bit = |at: u16, ty: u16| if looks >> at & 1 != 0 { ty } else { 0 };
                let types = bit(5, ty::ARTIFACT) | bit(6, ty::LAND);
                let copy = copy_val::pack(card, (looks >> 13 & 3) as u8, 0);
                let ctl = (looks >> 7 & 7) as u8;
                chars::remembered(copy, types, (looks & 0x1F) as u8, ctl, looks >> 15 != 0)
            }
        }
    }

    /// As a player is shown it.
    fn shown(self) -> Departed {
        let e = self.chars();
        let card = card(&e);
        let (owner, controller) = match self {
            Gone::Row(l) => (l.owner(), l.controller()),
            Gone::Links(_, _, looks) => ((looks >> 10 & 7) as u8, (looks >> 7 & 7) as u8),
        };
        Departed {
            obj: ObjRef::from_u32(self.obj()),
            card,
            face: if card != 0 { copy_val::face(e.copy) } else { 0 },
            owner,
            controller,
        }
    }
}

/// The objects that are gone, that two link rows say something of and that no ability on the stack has
/// for its source, each once. While a choice is open these are the ones that something names, or that a
/// trigger not on the stack yet lists (`act::gone_token`): any other is no choice, and it would take a
/// slot from one that is.
fn others<'a>(r: &'a Read<'a>) -> impl Iterator<Item = Gone<'a>> + 'a {
    let of_ability = move |o: u32| {
        r.slots
            .iter()
            .any(|a| own(r, a).is_some_and(|x| x.obj() == o))
    };
    let link =
        move |l: &LinkedAbilityRecord, k: usize, id: u16| l.link == id && used(r.links_free, k);
    let find = move |o: u32, id: u16| {
        let mut all = r.links.iter().enumerate();
        all.find(|(k, l)| link(l, *k, id) && l.owner == o)
            .map(|(_, l)| l.value)
    };
    r.links.iter().enumerate().filter_map(move |(k, l)| {
        let o = Some(l.owner).filter(|&o| link(l, k, GONE_CARD) && gone(r.slots, o))?;
        let looks = find(o, GONE_LOOKS)?;
        (!of_ability(o)).then_some(Gone::Links(o, l.value, looks))
    })
}

/// The slots that may stand for [`others`]: of each ability on the stack that stands for no
/// source of its own and that nothing targets, so is no choice itself, then the free slots.
fn spare<'a>(r: &'a Read<'a>) -> impl Iterator<Item = u16> + 'a {
    let stack = zone::stack(r.n);
    let ability = move |a: &Slot| a.zone == stack && a.stack_source != 0;
    let targeted = move |o: ObjRef| {
        let on = r.slots.iter().filter(move |a| a.zone == stack);
        let mut all = on.filter_map(|a| gx_state::event::stack_word::run(a.targets_at));
        all.any(|(at, k)| r.targets.get(at..at + k).is_some_and(|t| t.contains(&o)))
    };
    let slots = || r.slots.iter().enumerate();
    let on_stack = slots().filter(move |&(i, a)| {
        let o = ObjRef {
            slot: i as u16,
            incarnation: a.incarnation,
        };
        ability(a) && own(r, a).is_none() && !targeted(o)
    });
    // A slot nothing was ever in names no object.
    let free = slots().filter(|(_, s)| s.zone == zone::NONE && s.incarnation != 0);
    on_stack.chain(free).map(|(i, _)| i as u16)
}

/// Every source of damage that is gone and still known, with the slot that stands for it.
fn stand_ins<'a>(r: &'a Read<'a>) -> impl Iterator<Item = (u16, Gone<'a>)> + 'a {
    let first = move |i: usize, o: u32| {
        let before = r.slots.iter().take(i);
        !before.filter_map(|b| own(r, b)).any(|b| b.obj() == o)
    };
    let owns = r.slots.iter().enumerate().filter_map(move |(i, a)| {
        let x = own(r, a).filter(|x| first(i, x.obj()))?;
        Some((i as u16, x))
    });
    owns.chain(spare(r).zip(others(r)))
}

/// Marks the candidates of the source-of-damage choice at `at` that stand for a source that
/// is gone and passes `f`; nothing at a choice of anything else (`sources` false).
#[inline]
pub(super) fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    sources: bool,
    f: (&pf::Filter, &FilterCx),
) -> Result<(), StepError> {
    if sources {
        mark_gone(cx, at, f)
    } else {
        Ok(())
    }
}

#[cold]
#[inline(never)]
fn mark_gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    (f, fcx): (&pf::Filter, &FilterCx),
) -> Result<(), StepError> {
    // Engine point (CR 609.7a): wrong, a source that is gone is not offered.
    if gx_state::mutant::on("source-pick-forgets-a-departed-token") {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    gone_token::settle::<J, L, G>((&mut *cx.g, &mut *cx.d, &mut *cx.log), prog)?;
    // Engine point (CR 609.7a): wrong, only the source of an ability is offered.
    let only_own = gx_state::mutant::on("source-pick-forgets-a-token-without-an-ability");
    // Engine point (CR 609.7a, 608.2h): wrong, the filter of the choice is not asked.
    let any = gx_state::mutant::on("source-pick-asks-nothing-of-a-departed-token");
    let mut k = 0;
    loop {
        let slot = {
            let r = cx.g.regions();
            let read = Read::of(&r);
            let mut next = stand_ins(&read)
                .enumerate()
                .skip(k)
                .filter(|&(_, (slot, x))| {
                    let o = x.obj();
                    let own = r
                        .slots
                        .get(usize::from(slot))
                        .is_some_and(|a| a.stack_source == o);
                    // One that only a trigger not on the stack yet lists is kept, and is no choice.
                    (own || !only_own && is_named(&r, prog, o))
                        && (any
                            || pf::test(f, &chars::candidate(prog, &x.chars(), o, f, None), fcx))
                });
            let Some((i, (slot, _))) = next.next() else {
                return Ok(());
            };
            k = i + 1;
            slot
        };
        super::object::mark(cx, at, slot)?;
    }
}

/// Whether something waiting to act names the object `raw`, so that a choice of a source of
/// damage may offer it once it is gone (CR 609.7a).
///
/// A paid object is named by its tag, four bits of its incarnation, so a token that had the slot
/// sixteen incarnations before or after fits too. The tag means the oldest one that is remembered: a
/// payment writes none while an older one is (`cast::paid_object`).
pub(crate) fn is_named<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn gx_view::derive::Program,
    raw: u32,
) -> bool {
    // Engine point (CR 609.7a, 400.7): wrong, the tag means each token that it fits.
    let any = gx_state::mutant::on("source-pick-takes-a-later-token-for-the-paid-one");
    named_by_word(r, prog, raw)
        || mixed::names(&mixed::Refs::new(r, prog)).any(|n| n.is(raw))
            && (any || !has_older(r, raw))
}

/// Whether a token is remembered that had the slot of `raw` before it and has the same tag.
pub(crate) fn has_older<B: ?Sized>(r: &Regions<'_, B>, raw: u32) -> bool {
    use crate::marks::link::tag;
    let age = |o: u32| ObjRef::from_u32(o).incarnation;
    r.links.iter().enumerate().any(|(k, l)| {
        l.link == GONE_CARD
            && tag(l.owner) == tag(raw)
            && (age(l.owner).wrapping_sub(age(raw)) as i16) < 0
            && used(r.links_free, k)
    })
}

/// Whether something waiting to act names the object `raw` by its whole word.
fn named_by_word<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn gx_view::derive::Program,
    raw: u32,
) -> bool {
    mixed::names(&mixed::Refs::new(r, prog)).any(|n| matches!(n, mixed::Named::Word(w) if w == raw))
}

/// The source of damage that the picked object `obj` stands for: one that is gone
/// ([`stand_ins`]), else none, and the pick is the object itself.
pub(crate) fn named<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<u32> {
    // Engine point (CR 609.7a, 113.7a): wrong, the shield names the ability itself.
    if gx_state::mutant::on("departed-token-shield-names-the-ability") {
        return None;
    }
    let r = g.regions();
    let o = ObjRef::from_u32(obj);
    let s = r.slots.get(usize::from(o.slot))?;
    // Any other slot stands for itself.
    let stands = s.zone == zone::NONE || s.zone == zone::stack(r.n) && s.stack_source != 0;
    if s.incarnation != o.incarnation || !stands {
        return None;
    }
    let read = Read::of(&r);
    let mut all = stand_ins(&read);
    all.find(|&(slot, _)| slot == o.slot).map(|(_, x)| x.obj())
}

/// A source of damage that has ceased to exist, as a player is shown it: its last known
/// information (CR 608.2h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Departed {
    /// The object it was.
    pub obj: ObjRef,
    /// The card its characteristics were those of (CR 707.2), 0 for one that was face down.
    pub card: u16,
    /// The face of that card.
    pub face: u8,
    /// Its owner.
    pub owner: u8,
    /// Its last controller.
    pub controller: u8,
}

/// What [`shown`] reads of a store.
#[derive(Clone, Copy)]
pub struct Read<'a> {
    /// The control frames, the bytes in use, and the top frame if there is one.
    pub frames: (&'a [u8], u16, Option<u16>),
    /// Seat count N of the layout.
    pub n: usize,
    /// The slots.
    pub slots: &'a [Slot],
    /// The targets pool.
    pub targets: &'a [ObjRef],
    /// The last-known-information rows and their free mask (set bit = free row).
    pub lki: &'a [Lki],
    pub lki_free: &'a [u32],
    /// The links pool and its free mask (set bit = free row).
    pub links: &'a [LinkedAbilityRecord],
    pub links_free: &'a [u32],
}

impl<'a> From<RegionsRef<'a>> for Read<'a> {
    fn from(r: RegionsRef<'a>) -> Self {
        let top = (r.control.depth != 0).then_some(r.control.top);
        Read {
            frames: (r.frames, r.control.used, top),
            n: r.n,
            slots: r.slots,
            targets: r.targets,
            lki: r.lki,
            lki_free: r.lki_free,
            links: r.links,
            links_free: r.links_free,
        }
    }
}

impl<'a> Read<'a> {
    /// The pools of `r`, with no frame: all that [`stand_ins`] reads.
    fn of<B: ?Sized>(r: &'a Regions<'_, B>) -> Self {
        Read {
            frames: (&[], 0, None),
            n: r.n,
            slots: r.slots,
            targets: r.targets,
            lki: r.lki,
            lki_free: r.lki_free,
            links: r.links,
            links_free: r.links_free,
        }
    }
}

/// What the option that names the object in `slot` means at the open decision: the departed
/// source it stands for ([`stand_ins`]), when the decision is a choice of a source of damage.
/// Else the option is the object.
///
/// Cost: one frame read; at such a choice, what [`stand_ins`] reads.
pub fn shown(r: &Read<'_>, slot: u16) -> Option<Departed> {
    let (frames, used, top) = r.frames;
    let top = crate::control::frame_at(frames, used, top?)?;
    if top.kind != crate::control::FrameKind::Choose {
        return None;
    }
    let at = usize::from(top.at);
    let mixed = frames.get(at + super::CKIND)? & super::MIXED != 0;
    let flag = at + super::SET + 2 * super::set_bytes(r.slots.len()) + 2;
    if !mixed || *frames.get(flag)? != super::mixed::SOURCE_FLAG {
        return None;
    }
    let x = stand_ins(r).find(|&(i, _)| i == slot)?.1;
    // The slot of an ability always means its own source; any other slot only where it is a choice.
    let own = r.slots.get(usize::from(slot))?.stack_source == x.obj();
    let marks = at + super::SET + super::set_bytes(r.slots.len());
    let marked = frames.get(marks + usize::from(slot) / 8)? & 1 << (slot % 8) != 0;
    (own || marked).then(|| x.shown())
}
