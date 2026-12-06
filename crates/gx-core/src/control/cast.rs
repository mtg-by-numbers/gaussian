//! `gx-core::control::cast`: Cast (CR 601, 605).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Cast` frame (05-cast-frame.toml) runs CR 601.2a to 601.2i as stages
//! in the header's pc. [`begin`] opens the journal's undo mark first, then
//! pushes the frame, so a rollback removes the frame, the spell's move to
//! the stack and every payment together (CR 601.2, 734; D6):
//!
//! | pc | stage | CR |
//! |---|---|---|
//! | 0 | propose: `PushSpell` | 601.2a |
//! | 1 | announce: modes, alternative and additional costs (none read yet) | 601.2b |
//! | 2 | targets: one `Choose`-class decision per target, posed by this frame; each written by `StackWord` | 601.2c |
//! | 4 | check: every target still legal, else rollback | 601.2e |
//! | 5 | total: the locked cost into the cost plan's pips | 601.2f |
//! | 6 | mana window: mana abilities, then pay | 601.2g, 605.3a |
//! | 7 | pay: the pool pays the plan, else rollback | 601.2h |
//! | 8 | become cast: `CastCommitted`, close the mark, priority to the caster | 601.2i, 117.3c |
//! | 9 | costs: the alternative cost's tap part, a paid kicker's sacrifice (run after 5, before 6) | 601.2b, 601.2h, 702.33a |
//!
//! Stage 6 is the mana window (601.2g): when the caster has a mana ability
//! (the compile-time bit, 605.1a) it may activate, a `Choose`-class decision
//! lists those abilities (class `MANA`) and, once the pool pays the locked
//! total, `DONE`; each activation runs in an `Activate` frame above this one
//! (605.3b). Stage 3 (divide) is not built. [`list`] is the priority listing's direct scan,
//! standing in for `cast_cand`; it and the frame call the same tests
//! ([`castable`], `mana::plan`, `target::legal`), so a listed cast reaches
//! stage 8 whenever its targets exist.

use core::mem::offset_of;

use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::emit::close_mark_logged;
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::{cost, mana, target};

mod affinity;
mod announce;
pub mod autopay;
pub mod candidates;
pub mod convoke;
mod costmods;
pub(crate) mod costs;
mod facedown;
pub(in crate::control) mod faces;
mod flash;
mod flash_for;
mod flex;
mod fused_cost;
mod gift;
mod kick;
mod kick_cost;
pub(crate) mod legend;
mod list_help;
pub(crate) mod modes;
pub(crate) mod origin;
mod required_cost;
mod targets;
mod total;
mod turn_bound;
mod walk;
use announce::{Announce, announce_answer, announce_list, announcing};
pub use announce::{mode_of, share_of, unkicked_mask};
pub use autopay::autopay_on;
pub(crate) use faces::options as face_options;
pub use faces::{arg as operand, split};
pub use list_help::list;
pub use targets::targets_of;
mod begin;
mod resolving;
pub use begin::{Ready, begin, open, prepare, push_spell};
use candidates::listed;
pub use resolving::{
    begin_new_targets, begin_resolving, begin_resolving_as, begin_resolving_madness,
    begin_resolving_transformed, flag,
};

pub(super) use walk::SlotWalk;

const H: usize = FrameHeader::SIZE;
const OBJ: usize = offset_of!(CastFrame, obj);
const SEAT: usize = offset_of!(CastFrame, seat);
const CURSOR: usize = offset_of!(CastFrame, cursor);
const N_TGT: usize = offset_of!(CastFrame, n_tgt);
const MARK: usize = offset_of!(CastFrame, mark);
const PLAN: usize = offset_of!(CastFrame, plan);
const PART: usize = offset_of!(CastFrame, part);
/// The frame's `flags` byte.
const FLAGS: usize = offset_of!(CastFrame, flags);
const MODES: usize = offset_of!(CastFrame, modes);
const FROM: usize = offset_of!(CastFrame, from);
/// The frame's `face` and `cast_as` bytes, read as one u16 (PushSpell's `c`).
const FACE: usize = offset_of!(CastFrame, face);
/// Modes a mode word can name (`1 << v`, REVIEW-main F34).
const MAX_MODES: u32 = 32;
/// The cost plan's `x` (05-cost-plan.toml): 601.2b and a power cost write it.
pub(super) const X_AT: usize = PLAN + 14;
/// The cost plan's `addl` (05-cost-plan.toml: optional additional costs, 601.2b).
const ADDL_AT: usize = PLAN + 18;

/// Stage numbers in the frame header's pc.
pub mod stage {
    /// 601.2a.
    pub const PROPOSE: u16 = 0;
    /// 601.2b: modes, then X.
    pub const ANNOUNCE: u16 = 1;
    /// 601.2c.
    pub const TARGETS: u16 = 2;
    /// 601.2d: one share per target.
    pub const DIVIDE: u16 = 3;
    /// 601.2e.
    pub const CHECK: u16 = 4;
    /// 601.2f.
    pub const TOTAL: u16 = 5;
    /// 601.2g: the mana window.
    pub const MANA: u16 = 6;
    /// 601.2h.
    pub const PAY: u16 = 7;
    /// 601.2i.
    pub const COMMIT: u16 = 8;
    /// 601.2b, 601.2h: the alternative cost's non-mana parts, between
    /// `TOTAL` and the mana window.
    pub const COSTS: u16 = 9;
}

/// A target code's operand: seat `s` is `s`, slot `i` is `i + 16`.
const SLOT_BASE: u32 = crate::legal::operand::OBJECT_BASE;

fn spell_of<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Spell<'p>> {
    let (card, face) = {
        let s = g.regions().slots.get(slot as usize).copied()?;
        (s.card, s.face)
    };
    prog.spell(card, face)
}

/// The controller of stack object `o` (the caster, 601.2a).
fn controller<G: EmitStore>(g: &mut G, o: ObjRef) -> u8 {
    g.regions()
        .slots
        .get(usize::from(o.slot))
        .map_or(0, |s| s.controller())
}

fn header_byte<G: EmitStore>(g: &mut G, off: usize) -> u8 {
    let seat_fields = g.regions().header.seat_fields;
    seat_fields.get(off).copied().unwrap_or(0)
}

fn stack_empty<G: EmitStore>(g: &mut G) -> bool {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
}

/// Whether the turn plan's cursor names a main phase (CR 505.1, 307.5).
fn main_phase<G: EmitStore>(g: &mut G) -> bool {
    let c = g.regions().turn_plan.cursor;
    c == super::step::id::MAIN1 || c == super::step::id::MAIN2
}

/// The cost `spell` locks at 601.2f before cost statics (`costmods`): its mana cost and
/// additional cost, less `red`, the spell's own reduction ([`origin::own_reduction`]).
pub fn locked_total(spell: &Spell<'_>, red: &Pips) -> Pips {
    cost::total(&spell.cost, &[spell.additional], &[0; 8], red)
}

/// Whether `seat` may cast the card in `slot` now: in its hand, a spell,
/// timing (CR 117.1a, 307.5), a legal candidate for every target
/// (CR 601.2c) and a payable total (CR 601.2g). The listing and the frame
/// share it (05 "no dead end").
pub fn castable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    // 601.2f, 118.7: a program with cost modifiers has its own listing.
    let prog = cx.env.derive.prog;
    match (prog.has_cost_mods(), cx.env.flex_pips) {
        (false, false) => castable_in(cx, seat, slot, 0, &mut Listing::<false, false>::new()),
        (true, false) => castable_in(cx, seat, slot, 0, &mut Listing::<true, false>::new()),
        (false, true) => castable_in(cx, seat, slot, 0, &mut Listing::<false, true>::new()),
        (true, true) => castable_in(cx, seat, slot, 0, &mut Listing::<true, true>::new()),
    }
}

static EMPTY_SUPPLY: mana::Supply = mana::Supply::of([0; gx_state::event::mana::CELLS]);

/// What one listing computes once (audit W4B-3, W4B-5): the seat's mana
/// potential, and whether the last card's locked total was payable from it,
/// keyed by its card and face (a hand often holds copies of one card).
struct Listing<const MODS: bool, const FLEX: bool> {
    /// Cells-only potential when `!has_flex_mana()` and no sacrificing source
    /// is present: keeps `Flex` and `Multi` unzeroed on the hot path.
    cells: Option<[u32; gx_state::event::mana::CELLS]>,
    /// Full potential when flexible/multi sources or `supply()` need it.
    full: Option<mana::Supply>,
    paid: Option<(u16, u8, bool)>,
    seats_only: Option<(u16, u8)>, // a card and face whose targets are players only
    /// The battlefield's cost modifiers for the seat, once a card needs them.
    active: Option<costmods::Active>,
    /// The cells-only walk was tried before any target search, to pay first (`list_help`).
    tried: bool,
    /// Sorcery timing's window and the program's player rules, once read (`list_help`).
    window: Option<(bool, bool)>,
}

impl<const MODS: bool, const FLEX: bool> Listing<MODS, FLEX> {
    /// Nothing computed yet: writes only `None` tags, zeroing no `Supply`.
    #[inline]
    fn new() -> Self {
        Self {
            cells: None,
            full: None,
            paid: None,
            seats_only: None,
            active: None,
            tried: false,
            window: None,
        }
    }

    #[inline]
    pub(super) fn has_pot(&self) -> bool {
        self.cells.is_some() || self.full.is_some()
    }

    #[inline]
    pub(super) fn fill_pot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let mut cells = [0u32; gx_state::event::mana::CELLS];
        if super::activate::potential_cells_only(cx, seat, &mut cells)? {
            self.cells = Some(cells);
        } else {
            self.fill_pot_full(cx, seat)?;
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn fill_pot_full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let s = self
            .full
            .insert(mana::Supply::of([0; gx_state::event::mana::CELLS]));
        super::activate::try_potential_into(cx, seat, s)
    }

    #[inline]
    pub(super) fn pays(&self, pips: &Pips, admit: u128) -> bool {
        if let Some(c) = &self.cells {
            mana::pays_cells(c, pips, admit)
        } else if let Some(s) = &self.full {
            mana::pays(s, pips, admit)
        } else {
            false
        }
    }
}

/// [`castable`] with the seat's mana potential computed at most once per
/// listing, not once per hand card, and the payability of the same card's
/// locked total reused ([`Listing`]).
#[inline]
fn castable_in<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let (card, in_hand, _) = faces::read_card(cx.g, seat, slot);
    origin::alt_cast::listed(cx, seat, slot, (card, in_hand), face, memo)
}

/// Card types that are never cast (02 type bits): conspiracy, land, phenomenon,
/// plane, scheme, vanguard (CR 305.9, 311.2, 312.2, 313.2, 314.2, 315.3).
pub(crate) const UNCASTABLE: u16 = 1 << 2 | 1 << 8 | 1 << 9 | 1 << 10 | 1 << 12 | 1 << 14;

/// [`castable_in`] for a card already read: `at` is its card id and whether
/// its seat may cast it from where it is (a hand, or an adventure in exile,
/// CR 716.3d), so a listing reads the slot once per card.
#[inline(always)]
fn castable_card<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    at: (u16, bool),
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (card, in_hand) = at;
    // 903.8: a commander its owner may cast from the command zone.
    let command = !in_hand && super::commander::from_command(cx.g, seat, slot);
    // The printed checks and locked total depend only on (card, face) and the
    // board (fixed within a listing), so a second copy in hand reuses the previous
    // answer, before the program read, and re-checks only what its slot can change.
    if !command
        && let Some((c, f, ok)) = memo.paid
        && (c, f) == (card, face)
    {
        return list_help::copy_again(cx, memo, seat, (slot, card, face), ok && in_hand);
    }
    let read = prog.spell(card, face); // read in place; the pricing path copies it
    let Some(spell) = read.as_ref().filter(|_| in_hand || command) else {
        return Ok(false);
    };
    let swapped = fused_cost::listing(prog, card, face, spell);
    let spell = swapped.as_ref().unwrap_or(spell);
    // CR 601.3, 117.1a: a face's turn bound refuses the cast until the seat's
    // own turns begun reach it. The `has_casting` flag pays for the record read,
    // after the timing test when that is exact (`turn_bound::late`).
    let late = cx.env.has_casting && turn_bound::late(cx);
    if cx.env.has_casting && !late && turn_bound::refuses(cx, memo, seat, (card, face))? {
        return Ok(false);
    }
    // 307.5, 117.1a, 702.8a: sorcery timing unless flash on printed face.
    // 305.9, 311.2..315.3, 118.6, 205.4e: no-cost, uncastable, or legendary spell without a legend.
    let printed = prog.face(card, face);
    if printed.no_cost {
        return Ok(false);
    }
    if printed.types & UNCASTABLE != 0 {
        return Ok(false);
    }
    if !legend::legendary_allowed(cx, seat, printed.types, printed.supertypes)? {
        return Ok(false);
    }
    // CR 601.3c: a card's own flash-for permission prices its surcharge in.
    let mut ff = None;
    if spell.timing == Timing::Sorcery
        && printed.keywords & gx_view::chars::kw::FLASH == 0
        && !memo.sorcery_ok(cx, seat, (card, face))?
        && !flash_for::listed(cx, (card, face), spell, &mut ff)
    {
        return Ok(false);
    }
    let spell = ff.as_ref().unwrap_or(spell);
    if late && turn_bound::refuses(cx, memo, seat, (card, face))? {
        return Ok(false);
    }
    // CR 601.2b, 118.3, 118.8: a required cost nothing can pay is no cast.
    let mut own = None;
    if cx.env.has_casting && !required_cost::listed(cx, (seat, slot, face), spell, &mut own)? {
        return Ok(false);
    }
    let spell = own.as_ref().unwrap_or(spell);
    if !MODS && !FLEX && !command && list_help::cells_first(cx, memo, seat, spell.x) {
        return list_help::pay_first(cx, memo, seat, (slot, card, face), spell);
    }
    // CR 700.2a: a modal spell whose every target is not to be had may still
    // have a mode whose targets are.
    let mut spell = *spell;
    if !candidates::feasible_priced(cx, &mut spell, slot, seat)? {
        return Ok(false);
    }
    // 601.2f, 118.7: with cost modifiers the total is the battlefield's.
    if MODS {
        return costmods::pays(
            cx,
            memo,
            seat,
            (slot, card, face),
            &spell,
            costmods::PayOpt {
                command,
                face_down: None,
                printed_cost: true,
            },
        );
    }
    // The pool and the mana abilities it could still activate (601.2g).
    // By reference: the supply is read in place, never copied per card.
    if !memo.has_pot() {
        memo.fill_pot(cx, seat)?;
    }
    let red = origin::listed_reduction(cx, seat, slot, (card, face))?;
    if FLEX
        && let Some(ok) =
            flex::listing_plain(cx, memo, seat, (slot, card, face), &spell, &red, command)
    {
        return Ok(ok);
    }
    // 903.8: a commander cast from the command zone pays its tax, so its
    // answer is its own and is never shared with a copy in hand.
    if command {
        // One flag-gated admission mask read (0 with no restricted mana, #791).
        let admit = super::admit::listing_spell(cx, (card, face), None);
        let tax = super::commander::tax(cx.g, slot);
        let t = total::with_generic(locked_total(&spell, &red), tax);
        return convoke::pays(cx, seat, (card, face), memo.supply(), &t, admit);
    }
    list_help::pays_plain(cx, memo, seat, (card, face), &spell, &red)
}

fn obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> ObjRef {
    ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32)
}

/// Rolls the cast back to its mark (CR 601.2, 734.1): the frame, the spell's
/// move and every payment are undone; the seat keeps priority.
pub fn abandon<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    Ok(Flow::Continue)
}

/// The `Cast` frame's handler: runs the stage in its pc.
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let prog = cx.env.derive.prog;
    let o = obj(cx, f);
    // 601.2a: before the spell moves, the frame names the face cast.
    let face = cx.read(at + FACE, 2) as u32;
    let spell = if f.pc == stage::PROPOSE {
        faces::spell_at(cx.g, prog, o.slot, face as u8)
    } else {
        spell_of(cx.g, prog, o.slot)
    };
    let Some(spell) = spell else {
        return abandon(cx, f);
    };
    match f.pc {
        stage::PROPOSE => propose(cx, f, o, &spell, seat),
        stage::ANNOUNCE => {
            if let Some(flow) = origin::announce(cx, f, o, &spell)? {
                return Ok(flow);
            }
            if cx.read(at + PART, 1) == 0
                && let Some(flow) = kick::advance(cx, f, o, &spell, seat)?
            {
                return Ok(flow);
            }
            if let Some(flow) = gift::advance(cx, f, &spell, seat)? {
                return Ok(flow);
            }
            let part = cx.read(at + PART, 1) as u8;
            if announcing(&spell, part).is_some() || flex::pending(cx, f, o).is_some() {
                return Ok(ask(seat));
            }
            cx.set_pc(f.at, stage::TARGETS).map(|()| Flow::Continue)
        }
        stage::DIVIDE => {
            let i = cx.read(at + CURSOR, 1) as usize;
            if let Some(next) = modes::range(cx.g, prog, &spell, o).next_from(i) {
                if next != i {
                    cx.set(at + CURSOR, 1, next as u64)?;
                }
                return Ok(ask(seat));
            }
            cx.set_pc(f.at, stage::CHECK).map(|()| Flow::Continue)
        }
        stage::TARGETS => modes::targets_stage(cx, f, o, &spell, seat),
        stage::CHECK => {
            if !modes::targets_legal(cx, o, &spell)? {
                return abandon(cx, f);
            }
            if cx.read(at + FLAGS, 1) as u8 & flag::NEW_TARGETS != 0 {
                return resolving::new_targets_chosen(cx, f);
            }
            if !legend::slot_allowed(cx, o.slot, seat)? {
                return abandon(cx, f);
            }
            cx.set_pc(f.at, stage::TOTAL).map(|()| Flow::Continue)
        }
        stage::TOTAL => total::total(cx, f, o, &spell),
        stage::COSTS => costs::run(cx, f, o, seat),
        stage::MANA => pay::open(cx, f, seat),
        stage::PAY => {
            let t = cx.read(at + PLAN, 8).to_le_bytes();
            let admit = super::admit::admit(cx, f)?;
            if !mana::pay(cx, seat, &t, admit)? || !flex::pay_life(cx, f, seat)? {
                return abandon(cx, f);
            }
            costs::after_pay(cx, f, o)
        }
        stage::COMMIT => commit(cx, f, o, seat),
        _ => Err(StepError::BadFrame(f.at)),
    }
}

/// Stage 0 (601.2a): `PushSpell` through `act`, then the card's new
/// object on the stack, the target count and the next stage.
fn propose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    // 601.2a through `act` (D4; REVIEW-main-c078104 F24), so
    // replacements and triggers see the move. [`flag::PUSHED`] is
    // set first: a proposal that waits in a `Replace` frame comes
    // back here and only reads the result.
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::PUSHED == 0 {
        cx.set(at + FLAGS, 1, u64::from(fl | flag::PUSHED))?;
        // 601.2a, 709.3, 712.8b, 716.3: `c` is the face cast and its
        // cast-as mode, which the fold writes on the stack object.
        let face = cx.read(at + FACE, 2) as u32;
        let ev = Event::new(K::PushSpell, 0)
            .with_a(o.to_u32())
            .with_b(u32::from(spell.routine))
            .with_c(face)
            .with_seat(seat);
        if begin::push_spell(cx, f.at, ev)? == super::step::Proposed::Suspended {
            return Ok(Flow::Continue);
        }
    }
    // The card on the stack is a new object (400.7): its slot's
    // incarnation now. A move replaced away is no cast.
    let new = {
        let r = cx.g.regions();
        let stack = zone::stack(r.n);
        r.slots
            .get(o.slot as usize)
            .filter(|s| s.zone == stack)
            .map(|s| ObjRef {
                slot: o.slot,
                incarnation: s.incarnation,
            })
    };
    let Some(new) = new else {
        return abandon(cx, f);
    };
    // 601.2c, 702.174m: a gift-only target only follows a promise, which
    // stage 1 may still take; `gift::answer` writes the final count.
    if announce::check_order(spell).is_err() {
        abandon(cx, f)?;
        return Err(StepError::OutOfRange);
    }
    cx.set(at + OBJ, 4, u64::from(new.to_u32()))?;
    cx.set(at + N_TGT, 1, announce::targets_for(spell, 0) as u64)?;
    let next = if flex::needs_announce(cx, f, o, spell) {
        stage::ANNOUNCE
    } else {
        stage::TARGETS
    };
    cx.set_pc(f.at, next)?;
    Ok(Flow::Continue)
}

/// 601.2i: `CastCommitted` through `act`, so cast triggers and
/// replacements see it (D4, REVIEW-main F8); the mark closes, the frame
/// pops, and the caster receives priority with the pass count reset (CR
/// 117.3c). A `CastCommitted` that waits on a choice sets
/// [`flag::COMMITTED`]; the next entry only closes the mark.
fn commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    seat: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::COMMITTED == 0 {
        // CR 601.2b, 118.9: a spell cast by its alternative cost designates
        // which one (D-ARCH1 rule 2); the stack object keeps it through the
        // carry mask when it resolves into a permanent.
        if fl & flag::ALT != 0 {
            origin::designate_alt(cx, o)?;
        }
        // `cause` is the zone the spell was cast from (03 `CastCommitted`).
        let from = origin::rebound::note(cx, at, o)?;
        let ev = Event::new(K::CastCommitted, 0)
            .with_a(o.to_u32())
            .with_cause(from);
        if super::step::propose_one(cx, f.at, ev)? == super::step::Proposed::Suspended {
            cx.set(at + FLAGS, 1, u64::from(fl | flag::COMMITTED))?;
            return Ok(Flow::Continue);
        }
    }
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    close_mark_logged::<J, L, G>(cx.g, cx.log, h)
        .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    cx.pop()?;
    crate::trigger::keyword::ward_on_targets(cx, o, seat)?;
    // 608.2g: cast during a resolution, it returns to the `Resolve` frame
    // with no priority; the routine goes on.
    if cx
        .frame(f.below)
        .is_some_and(|p| p.kind == FrameKind::Resolve)
    {
        return Ok(Flow::Continue);
    }
    if let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Priority) {
        let pa = p.at as usize;
        cx.set(pa + offset_of!(FramePriority, passes), 1, 0)?;
        cx.set(pa + offset_of!(FramePriority, flags), 1, 0)?;
    }
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(seat), &[])?;
    Ok(Flow::Continue)
}

/// The target decision's list: every legal candidate for the target at the
/// frame's cursor, ascending (seats, then slots + 16).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind == DecisionKind::Choose && f.pc == stage::MANA {
        return pay::window(cx, f, sink);
    }
    if kind == DecisionKind::Choose && f.pc == stage::COSTS {
        return costs::list(cx, f, sink);
    }
    if kind == DecisionKind::Choose && matches!(f.pc, stage::ANNOUNCE | stage::DIVIDE) {
        return announce_list(cx, f, sink);
    }
    if kind != DecisionKind::Choose || f.pc != stage::TARGETS {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let o = obj(cx, f);
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    let Some(spell) = spell_of(cx.g, prog, o.slot) else {
        return Ok(());
    };
    if i < spell.targets.len() && candidates::upto::offer_done(cx, o.slot, i, sink) {
        let (by, ts) = (controller(cx.g, o), (spell.targets, i));
        // A view-pool stall reaches `step` counted, never a 0-option list (D5).
        listed(cx, ts, (o.slot, spell.modes == 0), (by, 0), |c| {
            sink.push(code(class::CHOOSE, c));
            true
        })?;
    }
    Ok(())
}

/// Answers a target decision: the chosen target is written by `StackWord`
/// and the cursor moves on (CR 601.2c).
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == stage::MANA {
        return pay::answer(cx, f, action);
    }
    if f.pc == stage::COSTS {
        return costs::answer(cx, f, action);
    }
    if matches!(f.pc, stage::ANNOUNCE | stage::DIVIDE) {
        return announce_answer(cx, f, action);
    }
    if class_of(action) != class::CHOOSE {
        return candidates::upto::answer_done(cx, f.at as usize, OBJ, action);
    }
    let at = f.at as usize;
    let o = obj(cx, f);
    let i = cx.read(at + CURSOR, 1) as u8;
    let n = cx.read(at + N_TGT, 1) as u8;
    let a = arg_of(action);
    // 601.2c, 115.5: only a listed candidate, never the spell itself (REVIEW-main F12).
    let seats = cx.seats() as u32;
    if (a < SLOT_BASE && a >= seats) || a == SLOT_BASE + u32::from(o.slot) {
        return Err(StepError::OutOfRange);
    }
    let v = if a < SLOT_BASE {
        a
    } else {
        let slot = (a - SLOT_BASE) as usize;
        let inc =
            cx.g.regions()
                .slots
                .get(slot)
                .map(|s| s.incarnation)
                .ok_or(StepError::OutOfRange)?;
        ObjRef {
            slot: slot as u16,
            incarnation: inc,
        }
        .to_u32()
    };
    let prog = cx.env.derive.prog;
    let spec = spell_of(cx.g, prog, o.slot).and_then(|s| s.targets.get(usize::from(i)).copied());
    let Some(spec) = spec else {
        return Err(StepError::OutOfRange);
    };
    let by = controller(cx.g, o);
    let colours = target::source_colours(cx, o.to_u32())?;
    let ok = target::legal(cx, &spec, v, (by, o.to_u32()), colours)?;
    if !ok || candidates::feasible::joint::answer_repeats(cx, o, v, i) {
        return Err(StepError::OutOfRange);
    }
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(stack_word::c(stack_word::TARGETS, i, n));
    cx.emit_with(&ev, &[])?;
    cx.set(at + CURSOR, 1, u64::from(i) + 1)
}

use super::pay;
pub use super::pay::ABANDON;
mod asked;
use asked::ask;
pub use asked::{Asked, asked, asked_admit};
