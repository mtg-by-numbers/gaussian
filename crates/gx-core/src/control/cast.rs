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
use gx_state::event::{EmitStore, Event};
use gx_state::event::{EventKind as K, close_mark, rollback, stack_word};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Held, Sink, arg_of, class, class_of, code};
use crate::{cost, mana, target};

mod announce;
pub mod autopay;
pub(super) mod candidates;
mod costmods;
mod faces;
pub(super) mod origin;
mod total;
use announce::{announce_answer, announce_list};
pub use announce::{mode_of, share_of};
pub use autopay::autopay_on;
pub use faces::{arg as operand, split};
mod begin;
mod resolving;
pub use begin::{Ready, begin, open, prepare, push_spell};
use candidates::{candidates, targets_feasible};
pub use resolving::{begin_new_targets, begin_resolving, flag};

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
/// The cost plan's `x` (05-cost-plan.toml: after the 14-byte pip vector).
const X_AT: usize = PLAN + 14;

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
    g.regions().seat_fields.get(off).copied().unwrap_or(0)
}

fn stack_empty<G: EmitStore>(g: &mut G) -> bool {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
}

/// Whether the current step is a main phase (CR 505.1, 307.5): the turn
/// plan's cursor names the precombat or postcombat main phase.
fn main_phase<G: EmitStore>(g: &mut G) -> bool {
    let c = g.regions().turn_plan.cursor;
    c == super::step::id::MAIN1 || c == super::step::id::MAIN2
}

/// The cost `spell` locks at 601.2f: its mana cost plus its additional
/// cost, before the increases and reductions of cost statics (`costmods`).
/// `red` is the spell's own reduction ([`origin::self_reduction`]).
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
    if cx.env.derive.prog.has_cost_mods() {
        castable_in(cx, seat, slot, 0, &mut Listing::<true>::new())
    } else {
        castable_in(cx, seat, slot, 0, &mut Listing::<false>::new())
    }
}

/// What one listing computes once (audit W4B-3, W4B-5): the seat's mana
/// potential, and whether the last card's locked total was payable from it,
/// keyed by its card and face (a hand often holds copies of one card).
struct Listing<const MODS: bool> {
    /// The potential, once `has_pot` is set: filled in place, never copied.
    pot: mana::Supply,
    has_pot: bool,
    paid: Option<(u16, u8, bool)>,
    /// The battlefield's cost modifiers for the seat, once a card needs them.
    active: Option<costmods::Active>,
}

impl<const MODS: bool> Listing<MODS> {
    /// Nothing computed yet: a literal, zeroed in place.
    #[inline]
    fn new() -> Self {
        Self {
            pot: mana::Supply::of([0; gx_state::event::mana::CELLS]),
            has_pot: false,
            paid: None,
            active: None,
        }
    }
}

/// [`castable`] with the seat's mana potential computed at most once per
/// listing, not once per hand card, and the payability of the same card's
/// locked total reused ([`Listing`]).
#[inline]
fn castable_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const MODS: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    face: u8,
    memo: &mut Listing<MODS>,
) -> Result<bool, StepError> {
    let (card, in_hand, _) = faces::read_card(cx.g, seat, slot);
    castable_card(cx, seat, slot, (card, in_hand), face, memo)
}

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
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    at: (u16, bool),
    face: u8,
    memo: &mut Listing<MODS>,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    let (card, in_hand) = at;
    // 903.8: a commander its owner may cast from the command zone.
    let command = !in_hand && super::commander::from_command(cx.g, seat, slot);
    let Some(spell) = prog.spell(card, face).filter(|_| in_hand || command) else {
        return Ok(false);
    };
    // 307.5, 117.1a: a sorcery needs the active seat, an empty stack and a
    // main phase (audit W4B-2, REVIEW-main F11).
    // 702.8a: flash, read from the printed face (a card in hand or in the
    // command zone), lets it be cast any time an instant could.
    let flash = prog.face(card, face).keywords & gx_view::chars::kw::FLASH != 0;
    if spell.timing == Timing::Sorcery
        && !flash
        && (header_byte(cx.g, offset_of!(SeatHeader, active)) != seat
            || !stack_empty(cx.g)
            || !main_phase(cx.g))
    {
        return Ok(false);
    }
    if !targets_feasible(cx, &spell, slot, seat)? {
        return Ok(false);
    }
    // The locked total depends only on the card and face (and the board,
    // fixed within a listing), so a copy of the last card has the same answer.
    if !command
        && let Some((c, f, ok)) = memo.paid
        && (c, f) == (card, face)
    {
        return Ok(ok);
    }
    // 601.2f, 118.7: with cost modifiers the total is the battlefield's.
    if MODS {
        return costmods::pays(cx, memo, seat, (slot, card, face), &spell, command);
    }
    // The pool and the mana abilities it could still activate (601.2g).
    // By reference: the supply is read in place, never copied per card.
    if !memo.has_pot {
        super::activate::potential_into(cx, seat, &mut memo.pot);
        memo.has_pot = true;
    }
    let cells = &memo.pot;
    // 601.2f: the spell's own "costs {N} less".
    let red = origin::self_reduction(prog, card, face);
    // 903.8: a commander cast from the command zone pays its tax, so its
    // answer is its own and is never shared with a copy in hand.
    if command {
        let admit = super::admit::listing(cx, seat, slot, None);
        let tax = super::commander::tax(cx.g, slot);
        return Ok(mana::pays(
            cells,
            &total::with_generic(locked_total(&spell, &red), tax),
            admit,
        ));
    }
    // With no restricted mana in the program the mask is the constant 0
    // (one flag read in `Env`), so the matching is built without it.
    let ok = if cx.env.restricted_mana {
        let admit = super::admit::listing(cx, seat, slot, None);
        mana::pays(cells, &locked_total(&spell, &red), admit)
    } else {
        mana::pays(cells, &locked_total(&spell, &red), 0)
    };
    memo.paid = Some((card, face, ok));
    Ok(ok)
}

/// Appends `seat`'s cast actions, `code(CAST, operand(slot, face, mode))`
/// ascending, to a priority decision's list (05: `legal` lists from
/// `cast_cand`; this direct scan stands in until it is built). One walk in
/// slot order over the hand, the seat's commanders in the command zone
/// (903.8) and, with faces, its cards on an adventure in exile (716.3d):
/// the codes ascend across zones (B-F17), every card is offered however
/// large the hand (audit W4B-12), and each slot is visited once (B-F52).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    // Casts by another way or from another zone (CR 601.2b): the casting
    // family's, merged into the printed ones by slot (canonical order).
    let mut other = cx.env.derive.prog.has_casting().then(Held::new);
    let merged = other
        .as_mut()
        .is_some_and(|h| h.fill(|s| origin::list(cx, seat, s)));
    let held = other.as_mut().filter(|_| merged);
    // 601.2f, 118.7: one copy of the listing for a program with cost
    // modifiers, one for a program with none (one program read).
    let more = if cx.env.derive.prog.has_cost_mods() {
        list_with(cx, seat, sink, Listing::<true>::new(), held)
    } else {
        list_with(cx, seat, sink, Listing::<false>::new(), held)
    };
    match other {
        Some(mut h) if merged => {
            if more {
                h.flush(u32::MAX, sink);
            }
        }
        Some(_) => origin::list(cx, seat, sink),
        None => {}
    }
}

/// [`list`] over `memo`.
#[inline(always)]
fn list_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const MODS: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    mut memo: Listing<MODS>,
    mut held: Option<&mut Held>,
) -> bool {
    // A program with no multi-faced card lists exactly as before faces
    // existed: one read of the program fact per listing (11, third build).
    let faced = cx.env.derive.prog.has_faces();
    let mut walk = SlotWalk::hand(cx.g, seat);
    let mut command = super::commander::next_in_command(cx.g, seat, None);
    while let Some(c) = command {
        walk.insert(c);
        command = super::commander::next_in_command(cx.g, seat, Some(c));
    }
    if faced {
        faces::adventures(cx.g, seat, &mut walk);
    }
    while let Some(slot) = walk.pop() {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(class::CAST, operand(slot, 0, 0)), sink)
        {
            return false;
        }
        let more = if faced {
            faces::list_card(cx, seat, slot, sink, &mut memo)
        } else {
            !castable_in(cx, seat, slot, 0, &mut memo).unwrap_or(false)
                || sink.push(code(class::CAST, operand(slot, 0, 0)))
        };
        if !more {
            return false;
        }
    }
    true
}

/// The slots a listing visits, taken back least first (B-F17, B-F52): a
/// bit per slot over the largest layout's slots, and the range of words
/// written, so a listing reads the words its cards touch and no other.
pub(super) struct SlotWalk {
    words: [u32; super::activate::SLOT_WORDS],
    lo: usize,
    hi: usize,
}

impl SlotWalk {
    /// `seat`'s hand, in one pass over its segment.
    pub(super) fn hand<G: EmitStore>(g: &mut G, seat: u8) -> Self {
        let mut w = Self {
            words: [0; super::activate::SLOT_WORDS],
            lo: super::activate::SLOT_WORDS,
            hi: 0,
        };
        let r = g.regions();
        for &s in zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))) {
            w.insert(s);
        }
        w
    }

    /// Adds `slot`.
    pub(super) fn insert(&mut self, slot: u16) {
        let k = usize::from(slot) / 32;
        if let Some(w) = self.words.get_mut(k) {
            *w |= 1 << (slot % 32);
            self.lo = self.lo.min(k);
            self.hi = self.hi.max(k + 1);
        }
    }

    /// Takes the least slot left.
    pub(super) fn pop(&mut self) -> Option<u16> {
        while self.lo < self.hi {
            let w = self.words.get_mut(self.lo)?;
            if *w != 0 {
                let b = w.trailing_zeros();
                *w &= *w - 1;
                return Some((32 * self.lo as u32 + b) as u16);
            }
            self.lo += 1;
        }
        None
    }
}

fn put(body: &mut [u8], at: usize, v: &[u8]) {
    if let Some(b) = body.get_mut(at..at + v.len()) {
        b.copy_from_slice(v);
    }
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
    rollback::<J, L, G>(cx.g, cx.d, cx.log, h, &mut [], &[])?;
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
            let part = cx.read(at + PART, 1) as u8;
            if announcing(&spell, part).is_some() {
                return Ok(ask(seat));
            }
            cx.set_pc(f.at, stage::TARGETS).map(|()| Flow::Continue)
        }
        stage::DIVIDE => {
            if (cx.read(at + CURSOR, 1) as usize) < spell.targets.len().min(8) {
                return Ok(ask(seat));
            }
            cx.set_pc(f.at, stage::CHECK).map(|()| Flow::Continue)
        }
        stage::TARGETS => {
            let i = cx.read(at + CURSOR, 1) as usize;
            if i >= spell.targets.len().min(8) {
                // 601.2d follows the targets when the spell divides.
                if spell.divide > 0 {
                    cx.set(at + CURSOR, 1, 0)?;
                    cx.set_pc(f.at, stage::DIVIDE)?;
                } else {
                    cx.set_pc(f.at, stage::CHECK)?;
                }
                return Ok(Flow::Continue);
            }
            Ok(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind: DecisionKind::Choose,
            }))
        }
        stage::CHECK => {
            if !targets_legal(cx, o, &spell)? {
                return abandon(cx, f);
            }
            if cx.read(at + FLAGS, 1) as u8 & flag::NEW_TARGETS != 0 {
                return resolving::new_targets_chosen(cx, f);
            }
            cx.set_pc(f.at, stage::TOTAL).map(|()| Flow::Continue)
        }
        stage::TOTAL => total::total(cx, f, o, &spell),
        stage::MANA => pay::open(cx, f, seat),
        stage::PAY => {
            let t = cx.read(at + PLAN, 8).to_le_bytes();
            let admit = super::admit::admit(cx, f);
            if !mana::pay(cx, seat, &t, admit)? {
                return abandon(cx, f);
            }
            cx.set_pc(f.at, stage::COMMIT).map(|()| Flow::Continue)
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
    cx.set(at + OBJ, 4, u64::from(new.to_u32()))?;
    cx.set(at + N_TGT, 1, spell.targets.len().min(8) as u64)?;
    let next = if spell.modes > 0 || spell.x || origin::wants_announce(cx, o) {
        stage::ANNOUNCE
    } else {
        stage::TARGETS
    };
    cx.set_pc(f.at, next)?;
    Ok(Flow::Continue)
}

/// The targets of stack object `o` (the targets pool run `targets_at`
/// names); `count` entries, each `NONE` when unwritten.
pub fn targets_of<G: EmitStore>(g: &mut G, o: ObjRef, count: usize) -> [u32; 8] {
    let mut out = [ObjRef::NONE.to_u32(); 8];
    let r = g.regions();
    let run = r
        .slots
        .get(o.slot as usize)
        .and_then(|s| stack_word::run(s.targets_at));
    let Some((first, n)) = run else {
        return out;
    };
    for (i, v) in out.iter_mut().enumerate().take(count.min(n).min(8)) {
        if let Some(t) = r.targets.get(first + i) {
            *v = t.to_u32();
        }
    }
    out
}

fn targets_legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let n = spell.targets.len().min(8);
    let t = targets_of(cx.g, o, n);
    let by = controller(cx.g, o);
    let colours = target::source_colours(cx, o.to_u32())?;
    for (spec, v) in spell.targets.iter().zip(t) {
        if !target::legal(cx, spec, v, (by, o.to_u32()), colours)? {
            return Ok(false);
        }
    }
    Ok(true)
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
        // `cause` is the zone the spell was cast from (03 `CastCommitted`).
        let from = cx.read(at + FROM, 1) as u8;
        let ev = Event::new(K::CastCommitted, 0)
            .with_a(o.to_u32())
            .with_cause(from);
        if begin::push_spell(cx, f.at, ev)? == super::step::Proposed::Suspended {
            cx.set(at + FLAGS, 1, u64::from(fl | flag::COMMITTED))?;
            return Ok(Flow::Continue);
        }
    }
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    close_mark(cx.g, h).map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    cx.pop()?;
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
) {
    if kind == DecisionKind::Choose && f.pc == stage::MANA {
        pay::window(cx, f, sink);
        return;
    }
    if kind == DecisionKind::Choose && matches!(f.pc, stage::ANNOUNCE | stage::DIVIDE) {
        announce_list(cx, f, sink);
        return;
    }
    if kind != DecisionKind::Choose || f.pc != stage::TARGETS {
        return;
    }
    let prog = cx.env.derive.prog;
    let o = obj(cx, f);
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    let Some(spell) = spell_of(cx.g, prog, o.slot) else {
        return;
    };
    if let Some(spec) = spell.targets.get(i) {
        let by = controller(cx.g, o);
        let _ = candidates(cx, spec, o.slot, (by, 0), |c| {
            sink.push(code(class::CHOOSE, c));
            true
        });
    }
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
    if matches!(f.pc, stage::ANNOUNCE | stage::DIVIDE) {
        return announce_answer(cx, f, action);
    }
    if class_of(action) != class::CHOOSE {
        return Err(StepError::OutOfRange);
    }
    let at = f.at as usize;
    let o = obj(cx, f);
    let i = cx.read(at + CURSOR, 1) as u8;
    let n = cx.read(at + N_TGT, 1) as u8;
    let a = arg_of(action);
    // 601.2c, 115.5: only a listed candidate, never the spell itself
    // (REVIEW-main F12).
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
    if !target::legal(cx, &spec, v, (by, o.to_u32()), colours)? {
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
pub use asked::{Asked, asked};

/// A `Choose`-class decision for the caster, posed by this frame.
fn ask(seat: u8) -> Flow {
    Flow::Decide(Ask {
        seat,
        answerer: seat,
        kind: DecisionKind::Choose,
    })
}

/// What stage 1 still announces (CR 601.2b: modes, then X), from the
/// frame's `part` byte: 0 nothing yet, 1 the mode chosen, 2 done.
fn announcing(spell: &Spell<'_>, part: u8) -> Option<Announce> {
    if spell.modes > 0 && part == 0 {
        Some(Announce::Mode)
    } else if spell.x && part < 2 {
        Some(Announce::X)
    } else {
        None
    }
}

/// A stage 1 choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Announce {
    /// One of the spell's modes (CR 700.2a).
    Mode,
    /// The value of X (CR 107.3a).
    X,
}

/// The frame's spell and stack object.
fn frame_spell<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &'p dyn gx_view::derive::Program,
    f: FrameRef,
) -> Option<(Spell<'p>, ObjRef)> {
    let o = obj(cx, f);
    spell_of(cx.g, prog, o.slot).map(|s| (s, o))
}
